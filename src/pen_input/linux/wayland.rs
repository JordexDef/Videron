//! GPUI owns the display. A separate event queue receives only seat contacts,
//! never dispatches GPUI's queue and is joined before the native window drops.
use super::readable;
use crate::pen_input::{Kind, Phase, Sample, native::normalized};
use std::{collections::HashMap, os::unix::net::UnixStream};
use wayland_backend::client::{Backend, WaylandError};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, WEnum,
    protocol::{wl_registry, wl_seat, wl_touch},
};
use wayland_protocols::wp::tablet::zv2::client::{
    zwp_tablet_manager_v2 as manager, zwp_tablet_pad_group_v2 as group,
    zwp_tablet_pad_ring_v2 as ring, zwp_tablet_pad_strip_v2 as strip, zwp_tablet_pad_v2 as pad,
    zwp_tablet_seat_v2 as seat, zwp_tablet_tool_v2 as tool, zwp_tablet_v2 as tablet,
};

#[derive(Default)]
struct Pen {
    inside: bool,
    down: bool,
    pending: Option<Phase>,
    x: f32,
    y: f32,
    pressure: Option<f32>,
}
struct Seat {
    raw: wl_seat::WlSeat,
    touch: Option<wl_touch::WlTouch>,
    tablet: Option<seat::ZwpTabletSeatV2>,
}
struct State {
    surface: usize,
    tx: async_channel::Sender<Sample>,
    seats: HashMap<u32, Seat>,
    manager: Option<manager::ZwpTabletManagerV2>,
    points: HashMap<i32, Sample>,
    tools: HashMap<u32, Pen>,
}
impl State {
    fn connect(&mut self, qh: &QueueHandle<Self>) {
        if let Some(manager) = &self.manager {
            for seat in self.seats.values_mut() {
                if seat.tablet.is_none() {
                    seat.tablet = Some(manager.get_tablet_seat(&seat.raw, qh, ()));
                }
            }
        }
    }
    fn cancel_touch(&mut self) {
        for (_, s) in self.points.drain() {
            let _ = self.tx.try_send(Sample {
                phase: Phase::Cancel,
                ..s
            });
        }
    }
    fn remove(&mut self, name: u32) {
        if let Some(seat) = self.seats.remove(&name) {
            self.cancel_touch();
            if let Some(t) = seat.touch {
                t.release();
            }
            if let Some(t) = seat.tablet {
                t.destroy();
            }
            if seat.raw.version() >= 5 {
                seat.raw.release();
            }
        }
    }
}
impl Dispatch<wl_registry::WlRegistry, ()> for State {
    fn event(
        s: &mut Self,
        reg: &wl_registry::WlRegistry,
        e: wl_registry::Event,
        _: &(),
        _: &Connection,
        q: &QueueHandle<Self>,
    ) {
        match e {
            wl_registry::Event::Global {
                name,
                interface,
                version,
            } if interface == "wl_seat" && version >= 3 => {
                s.seats.insert(
                    name,
                    Seat {
                        raw: reg.bind(name, version.min(7), q, name),
                        touch: None,
                        tablet: None,
                    },
                );
                s.connect(q);
            }
            wl_registry::Event::Global {
                name, interface, ..
            } if interface == "zwp_tablet_manager_v2" && s.manager.is_none() => {
                s.manager = Some(reg.bind(name, 1, q, ()));
                s.connect(q);
            }
            wl_registry::Event::GlobalRemove { name } => s.remove(name),
            _ => {}
        }
    }
}
impl Dispatch<wl_seat::WlSeat, u32> for State {
    fn event(
        s: &mut Self,
        raw: &wl_seat::WlSeat,
        e: wl_seat::Event,
        name: &u32,
        _: &Connection,
        q: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(c),
        } = e
            && let Some(seat) = s.seats.get_mut(name)
        {
            if c.contains(wl_seat::Capability::Touch) {
                if seat.touch.is_none() {
                    seat.touch = Some(raw.get_touch(q, ()));
                }
            } else if let Some(t) = seat.touch.take() {
                t.release();
                s.cancel_touch();
            }
        }
    }
}
impl Dispatch<wl_touch::WlTouch, ()> for State {
    fn event(
        s: &mut Self,
        _: &wl_touch::WlTouch,
        e: wl_touch::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let sample = match e {
            wl_touch::Event::Down {
                surface, id, x, y, ..
            } if surface.id().as_ptr() as usize == s.surface => {
                let sample = Sample {
                    id: id as u32,
                    x: x as f32,
                    y: y as f32,
                    kind: Kind::Touch,
                    phase: Phase::Down,
                    pressure: None,
                };
                s.points.insert(id, sample);
                sample
            }
            wl_touch::Event::Motion { id, x, y, .. } => {
                let Some(sample) = s.points.get_mut(&id) else {
                    return;
                };
                sample.x = x as f32;
                sample.y = y as f32;
                sample.phase = Phase::Move;
                *sample
            }
            wl_touch::Event::Up { id, .. } => {
                let Some(sample) = s.points.remove(&id) else {
                    return;
                };
                Sample {
                    phase: Phase::Up,
                    ..sample
                }
            }
            wl_touch::Event::Cancel => return s.cancel_touch(),
            _ => return,
        };
        let _ = s.tx.try_send(sample);
    }
}
impl Dispatch<seat::ZwpTabletSeatV2, ()> for State {
    fn event(
        _: &mut Self,
        _: &seat::ZwpTabletSeatV2,
        _: seat::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
    wayland_client::event_created_child!(State,seat::ZwpTabletSeatV2,[
        seat::EVT_TABLET_ADDED_OPCODE=>(tablet::ZwpTabletV2,()),
        seat::EVT_TOOL_ADDED_OPCODE=>(tool::ZwpTabletToolV2,()),
        seat::EVT_PAD_ADDED_OPCODE=>(pad::ZwpTabletPadV2,()),
    ]);
}
impl Dispatch<tool::ZwpTabletToolV2, ()> for State {
    fn event(
        s: &mut Self,
        t: &tool::ZwpTabletToolV2,
        e: tool::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let id = t.id().protocol_id();
        let pen = s.tools.entry(id).or_default();
        let tx = &s.tx;
        let send = |pen: &Pen, phase| {
            let _ = tx.try_send(Sample {
                id,
                x: pen.x,
                y: pen.y,
                pressure: pen.pressure,
                phase,
                kind: Kind::Pen,
            });
        };
        match e {
            tool::Event::ProximityIn { surface, .. } => {
                pen.inside = surface.id().as_ptr() as usize == s.surface
            }
            tool::Event::ProximityOut | tool::Event::Removed => {
                if pen.down {
                    send(
                        pen,
                        if pen.pending == Some(Phase::Up) {
                            Phase::Up
                        } else {
                            Phase::Cancel
                        },
                    );
                }
                s.tools.remove(&id);
                if matches!(e, tool::Event::Removed) {
                    t.destroy();
                }
            }
            tool::Event::Motion { x, y } => {
                pen.x = x as f32;
                pen.y = y as f32;
            }
            tool::Event::Pressure { pressure } => {
                pen.pressure = normalized(pressure.into(), 0., 65535.)
            }
            tool::Event::Down { .. } if pen.inside => pen.pending = Some(Phase::Down),
            tool::Event::Up if pen.down => pen.pending = Some(Phase::Up),
            tool::Event::Frame { .. } if pen.inside => {
                if let Some(phase) = pen.pending.take() {
                    pen.down = phase == Phase::Down;
                    send(pen, phase);
                } else if pen.down {
                    send(pen, Phase::Move);
                }
            }
            _ => {}
        }
    }
}
impl Dispatch<tablet::ZwpTabletV2, ()> for State {
    fn event(
        _: &mut Self,
        t: &tablet::ZwpTabletV2,
        e: tablet::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if matches!(e, tablet::Event::Removed) {
            t.destroy();
        }
    }
}
impl Dispatch<pad::ZwpTabletPadV2, ()> for State {
    fn event(
        _: &mut Self,
        t: &pad::ZwpTabletPadV2,
        e: pad::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if matches!(e, pad::Event::Removed) {
            t.destroy();
        }
    }
    wayland_client::event_created_child!(State,pad::ZwpTabletPadV2,[pad::EVT_GROUP_OPCODE=>(group::ZwpTabletPadGroupV2,())]);
}
impl Dispatch<group::ZwpTabletPadGroupV2, ()> for State {
    fn event(
        _: &mut Self,
        _: &group::ZwpTabletPadGroupV2,
        _: group::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
    wayland_client::event_created_child!(State,group::ZwpTabletPadGroupV2,[
        group::EVT_RING_OPCODE=>(ring::ZwpTabletPadRingV2,()),
        group::EVT_STRIP_OPCODE=>(strip::ZwpTabletPadStripV2,()),
    ]);
}
wayland_client::delegate_noop!(State:ignore manager::ZwpTabletManagerV2);
wayland_client::delegate_noop!(State:ignore ring::ZwpTabletPadRingV2);
wayland_client::delegate_noop!(State:ignore strip::ZwpTabletPadStripV2);

pub(super) unsafe fn listen(
    display: usize,
    surface: usize,
    tx: async_channel::Sender<Sample>,
    stop: UnixStream,
) {
    // SAFETY: the owner joins us before destroying the native GPUI display.
    let conn =
        Connection::from_backend(unsafe { Backend::from_foreign_display(display as *mut _) });
    let mut queue = conn.new_event_queue::<State>();
    let _registry = conn.display().get_registry(&queue.handle(), ());
    let mut state = State {
        surface,
        tx,
        seats: Default::default(),
        manager: None,
        points: Default::default(),
        tools: Default::default(),
    };
    while !state.tx.is_closed() {
        if queue.dispatch_pending(&mut state).is_err() {
            break;
        }
        if let Err(e) = conn.flush()
            && !matches!(e,WaylandError::Io(ref io) if io.kind()==std::io::ErrorKind::WouldBlock)
        {
            break;
        }
        let Some(guard) = queue.prepare_read() else {
            continue;
        };
        if !readable(guard.connection_fd(), &stop) {
            break;
        }
        if let Err(e) = guard.read()
            && !matches!(e,WaylandError::Io(ref io) if io.kind()==std::io::ErrorKind::WouldBlock)
        {
            break;
        }
    }
    for id in state.seats.keys().copied().collect::<Vec<_>>() {
        state.remove(id);
    }
    if let Some(m) = state.manager.take() {
        m.destroy();
    }
    let _ = conn.flush();
}
