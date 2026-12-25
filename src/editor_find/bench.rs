//! Window timings for Ctrl+F on two synthetic notes. Mount a normal editor
//! under the existing map shell without subscribing to autosave. The map,
//! working copy and editor cache must outlive the benchmark unchanged.
use super::*;
use crate::{DARK, MapView};
use std::time::Instant;

const WARM: usize = 10;
const SAMPLES: usize = 60;
const QUERY: &str = r"Item ([0-9]{4})";
const WITH: &str = "Shot $1";

fn fixture(canvas: bool) -> Value {
    let styled = json!({"type":"paragraph","listStyle":"task","runs":[
        {"text":"Item ","bold":true},
        {"text":"0000","italic":true,"href":"https://example.org/item"}
    ]});
    if !canvas {
        // Most matches are off-screen, even inside the first visible block.
        let mut blocks = vec![styled];
        for first in (0..10_000).step_by(250) {
            let text = (first.max(1)..first + 250)
                .map(|n| format!("Item {n:04} | review before export\n"))
                .collect::<String>();
            blocks.push(json!({"type":"code","language":"text","text":text}));
        }
        return json!({"type":"text","body":blocks});
    }
    let mut cells = json!({});
    for n in 1..1000 {
        let c = videron_map::legacy_table::column((n - 1) % 10);
        cells[format!("{c}{}", 1 + (n - 1) / 10)] = format!("Item {n:04}").into();
    }
    // Both the formula and locked label match but must never change.
    cells["J100"] = json!("=\"Item 2000\"");
    json!({"type":"canvas","board":{"version":2,"elements":[
        {"id":"brief","type":"text","x":0,"y":0,"w":300,"h":110,"fontSize":18,
            "text":"Item 0000","body":[styled]},
        {"id":"sheet","type":"table","x":500,"y":0,"w":1400,"h":3200,
            "rows":100,"cols":10,"cells":cells},
        {"id":"label","type":"rect","x":40,"y":250,"w":210,"h":60,
            "locked":true,"label":"Item 3000"}
    ]}})
}

fn verify_edit(editor: &Editor, canvas: bool) {
    let body = &editor.doc.body;
    let block = if canvas {
        let elements = &body[0]["board"]["elements"];
        assert_eq!(elements[0]["text"], "Shot 0000");
        assert_eq!(elements[1]["cells"]["I100"], "Shot 0999");
        assert_eq!(elements[1]["cells"]["J100"], "=\"Item 2000\"");
        assert_eq!(elements[2]["label"], "Item 3000");
        &elements[0]["body"][0]
    } else {
        assert!(
            body.last().unwrap()["text"]
                .as_str()
                .unwrap()
                .contains("Shot 9999")
        );
        &body[0]
    };
    assert_eq!(block["runs"][0]["text"], "Shot ");
    assert_eq!(block["runs"][0]["bold"], true);
    assert_eq!(block["runs"][1]["text"], "0000");
    assert_eq!(block["runs"][1]["italic"], true);
    assert_eq!(block["runs"][1]["href"], "https://example.org/item");
}

impl Editor {
    // Await publication on the GPUI thread. Polling a timer would round
    // every sample up by a scheduler tick, especially on Windows.
    pub(crate) async fn wait_find(h: WindowHandle<MapView>, cx: &mut AsyncApp) {
        let waiting = h
            .update(cx, |v, _, cx| {
                let root = v.editors.current.as_ref().unwrap();
                let drawing = root.read(cx).expanded_board();
                let editor = drawing.as_ref().unwrap_or(root);
                if !editor.read(cx).find_pending() {
                    return None;
                }
                let (send, receive) = futures_channel::oneshot::channel();
                let mut send = Some(send);
                let watch = cx.observe(editor, move |_, editor, cx| {
                    if !editor.read(cx).find_pending()
                        && let Some(send) = send.take()
                    {
                        let _ = send.send(());
                    }
                });
                Some((watch, receive))
            })
            .unwrap();
        if let Some((_watch, receive)) = waiting {
            receive
                .await
                .expect("editor dropped before search completed");
        }
    }

    pub(crate) async fn measure_find(
        h: WindowHandle<MapView>,
        cx: &mut AsyncApp,
        target: usize,
        draw: impl Fn(&mut AsyncApp) -> f64,
    ) {
        let press = async |cx: &mut AsyncApp, key: &'static str| {
            let event = PlatformInput::KeyDown(KeyDownEvent {
                keystroke: Keystroke::parse(key).unwrap(),
                is_held: false,
                prefer_character_input: false,
            });
            let begin = Instant::now();
            AnyWindowHandle::from(h)
                .update(cx, |_, w, cx| w.dispatch_event(event, cx))
                .unwrap();
            let dispatch = begin.elapsed().as_secs_f64() * 1000.;
            Self::wait_find(h, cx).await;
            draw(cx);
            [dispatch, begin.elapsed().as_secs_f64() * 1000.]
        };
        for (canvas, name, hits, locked) in [(false, "text", 10_000, 0), (true, "canvas", 1002, 2)]
        {
            let mut note = fixture(canvas);
            let editor = h
                .update(cx, |v, w, cx| {
                    assert!(v.preview.is_none() && v.editors.current.is_none());
                    let node = &v.scene().nodes[target];
                    note["title"] = node.title.clone().into();
                    let id = node.id.clone();
                    let editor = cx.new(|cx| Self::new(id, &note, false, 980., DARK, cx));
                    v.preview = Some(target);
                    v.editors.current = Some(editor.clone());
                    editor.read(cx).focus.clone().focus(w, cx);
                    cx.notify();
                    editor
                })
                .unwrap();
            draw(cx);
            let before = h
                .update(cx, |_, w, cx| {
                    editor.update(cx, |ed, cx| {
                        let [query, template] = if canvas {
                            ed.open_canvas_find(true, w, cx);
                            ed.check_canvas_find().unwrap().0
                        } else {
                            ed.focus_find(true, w, cx);
                            [ed.query.clone().unwrap(), ed.replace.clone().unwrap()]
                        };
                        query.update(cx, |q, cx| q.set_display_value(QUERY, w, cx));
                        template.update(cx, |f, cx| f.set_display_value(WITH, w, cx));
                        ed.doc.body.clone()
                    })
                })
                .unwrap();
            Self::wait_find(h, cx).await;
            draw(cx);
            let check = |cx: &AsyncApp, n: usize, edited: bool| {
                h.read_with(cx, |v, cx| {
                    assert!(v.editors.current.as_ref() == Some(&editor));
                    let ed = editor.read(cx);
                    assert!(!ed.find_pending() && ed.finder.error.is_none());
                    let count = if canvas {
                        ed.check_canvas_find().unwrap().2
                    } else {
                        ed.finder.hits.len()
                    };
                    assert_eq!(count, n, "{name} hit count");
                    if edited {
                        verify_edit(ed, canvas);
                    } else {
                        assert!(ed.doc.body == before);
                    }
                })
                .unwrap();
            };
            check(cx, 0, false);
            let mut times: [Vec<f64>; 6] = std::array::from_fn(|_| Vec::with_capacity(SAMPLES));
            println!(
                "note find {name} {hits} hits {locked} read-only; {WARM} warmups {SAMPLES} samples"
            );
            for i in 0..WARM + SAMPLES {
                // Alt+R runs the actual compilation, scan and highlight path.
                let search = press(cx, "alt-r").await;
                check(cx, hits, false);
                let replace = press(cx, "ctrl-alt-enter").await;
                check(cx, locked, true);
                let undo = press(cx, "ctrl-z").await;
                check(cx, hits, false);
                press(cx, "alt-r").await;
                check(cx, 0, false);
                if i >= WARM {
                    for (series, sample) in times
                        .iter_mut()
                        .zip([search, replace, undo].into_iter().flatten())
                    {
                        series.push(sample);
                    }
                }
            }
            for (label, mut series) in [
                "regex",
                "regex to draw",
                "replace",
                "replace to draw",
                "undo",
                "undo to draw",
            ]
            .into_iter()
            .zip(times)
            {
                series.sort_by(f64::total_cmp);
                println!(
                    "note find {name} {label} ms p50 {:.3} p95 {:.3} max {:.3}",
                    (series[29] + series[30]) * 0.5,
                    series[56],
                    series[59]
                );
            }
            h.update(cx, |v, w, cx| {
                v.editors.current = None;
                v.preview = None;
                v.focus.focus(w, cx);
                cx.notify();
            })
            .unwrap();
            draw(cx);
        }
    }
}
