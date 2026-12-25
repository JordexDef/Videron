//! XI2 touch ownership is selected only on this window. Pressure is
//! supplemental to GPUI's existing XInput2 motion stream.
use super::{Analog, AxisState, readable};
use crate::pen_input::{
    Kind, Phase, Sample,
    native::{fixed, normalized, packed_axis},
};
use std::{
    collections::HashMap,
    os::{fd::AsFd, unix::net::UnixStream},
    time::Instant,
};
use x11rb::{
    connection::Connection,
    protocol::{
        Event,
        xinput::{self, ConnectionExt as _, DeviceClassData, XIEventMask},
        xproto::ConnectionExt as _,
    },
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Axes = HashMap<u16, (u16, f64, f64)>;
fn number(v: xinput::Fp3232) -> f64 {
    fixed(v.integral, v.frac)
}
fn devices(c: &impl Connection, window: u32) -> Result<Axes> {
    let pressure = c.intern_atom(true, b"Abs Pressure")?.reply()?.atom;
    let mut axes = Axes::new();
    if pressure != 0 {
        for dev in c.xinput_xi_query_device(0u16)?.reply()?.infos {
            if !dev.enabled
                || dev
                    .classes
                    .iter()
                    .any(|a| matches!(a.data, DeviceClassData::Touch(_)))
            {
                continue;
            }
            for a in dev.classes {
                if let DeviceClassData::Valuator(value) = a.data
                    && value.label == pressure
                {
                    axes.insert(
                        dev.deviceid,
                        (value.number, number(value.min), number(value.max)),
                    );
                }
            }
        }
    }
    let mut mask = XIEventMask::TOUCH_BEGIN
        | XIEventMask::TOUCH_UPDATE
        | XIEventMask::TOUCH_END
        | XIEventMask::DEVICE_CHANGED;
    if !axes.is_empty() {
        mask |= XIEventMask::MOTION;
    }
    c.xinput_xi_select_events(
        window,
        &[xinput::EventMask {
            deviceid: 1,
            mask: vec![mask],
        }],
    )?
    .check()?;
    Ok(axes)
}

pub(super) fn listen(
    window: u32,
    tx: async_channel::Sender<Sample>,
    axis: AxisState,
    stop: UnixStream,
) -> Result<()> {
    let (c, _) = x11rb::connect(None)?;
    let v = c.xinput_xi_query_version(2, 2)?.reply()?;
    if (v.major_version, v.minor_version) < (2, 2) {
        return Ok(());
    }
    let mut axes = devices(&c, window)?;
    let mut previous = HashMap::new();
    let pixel = |q: i32| q as f32 / 65536.;
    while !tx.is_closed() {
        let Some(event) = c.poll_for_event()? else {
            if !readable(c.stream().as_fd(), &stop) {
                break;
            }
            continue;
        };
        let (e, phase) = match event {
            Event::XinputTouchBegin(e) => (e, Phase::Down),
            Event::XinputTouchUpdate(e) => (e, Phase::Move),
            Event::XinputTouchEnd(e) => (e, Phase::Up),
            Event::XinputDeviceChanged(_) => {
                axes = devices(&c, window)?;
                previous.clear();
                continue;
            }
            Event::XinputMotion(m) if m.event == window => {
                let Some(&(number_index, min, max)) = axes.get(&m.sourceid) else {
                    continue;
                };
                if let Some(i) = packed_axis(&m.valuator_mask, number_index)
                    && let Some(value) = m.axisvalues.get(i)
                    && let Some(p) = normalized(number(*value), min, max)
                {
                    previous.insert(m.sourceid, p);
                }
                if let Ok(mut a) = axis.lock() {
                    *a = previous.get(&m.sourceid).map(|p| Analog {
                        at: Instant::now(),
                        x: pixel(m.event_x),
                        y: pixel(m.event_y),
                        pressure: *p,
                    });
                }
                continue;
            }
            _ => continue,
        };
        if e.event == window {
            let _ = tx.try_send(Sample {
                id: e.detail,
                x: pixel(e.event_x),
                y: pixel(e.event_y),
                kind: Kind::Touch,
                phase,
                pressure: None,
            });
        }
    }
    Ok(())
}
