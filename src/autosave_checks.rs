//! GPUI half of tests/autosave_restart.rs. Keep both password dialogs,
//! the input's editing events and the background queues on the actual UI path.
use super::*;
use sha2::{Digest, Sha256};

const DRAFT: &str = "Черновик без Enter · 341";
const CANCEL: &str = "Отменённое название · 652";
const CONFIRM: &str = "Подтверждённое название · 794";

pub(crate) async fn recovery_stage(handle: WindowHandle<MapView>, cx: &mut AsyncApp, stage: &str) {
    let dir = std::path::PathBuf::from(std::env::var_os("VIDERON_RECOVERY_FIXTURE").unwrap());
    assert!(
        dir.file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("vd-recovery-test-")
    );
    let path = dir.join("library.json");
    let before = fs::read(&path).unwrap();
    match stage {
        "draft" | "recover" => {
            assert!(before == include_bytes!("../fixtures/protected/library.json"))
        }
        "confirm" => assert_eq!(
            Sha256::digest(&before)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>(),
            std::env::var("VIDERON_RECOVERY_DIGEST").unwrap()
        ),
        _ => panic!("unexpected recovery stage"),
    }

    handle
        .update(cx, |v, _, cx| v.load_path(path.clone(), None, cx))
        .unwrap();
    wait_for(handle, cx, "file password", |v| {
        v.io.pending_path.is_some() || v.io.dialog.is_some()
    })
    .await;
    type_in_dialog(handle, cx, PROJECT, true);
    wait_for(handle, cx, "file loaded", |v| v.io.dialog.is_none()).await;
    let file = cx.update(|cx| {
        cx.windows()
            .iter()
            .filter_map(|win| win.downcast::<MapView>())
            .find(|h| h != &handle)
            .expect("workspace window")
    });
    file.update(cx, |_, w, _| w.resize(size(px(1220.), px(840.))))
        .unwrap();
    for _ in 0..50 {
        cx.background_executor()
            .timer(Duration::from_millis(20))
            .await;
        if file.update(cx, |_, w, _| viewport(w).x > 800.).unwrap() {
            break;
        }
    }
    check_open(file, cx, &path, "personal").await;
    open_note(file, cx).await;
    if stage == "recover" {
        wait_for(file, cx, "initial autosave", |v| v.io.auto.saved()).await;
        themes(file, cx, "recovered");
    }
    let expected = if stage == "draft" {
        "Полевой журнал"
    } else {
        DRAFT
    };
    file.update(cx, |v, w, cx| {
        assert_eq!(v.io.private.as_ref().unwrap().title(), expected);
        v.act(Action::RenameNote, w, cx);
    })
    .unwrap();
    let baseline = fs::read(&path).unwrap();
    if stage == "recover" {
        assert!(baseline != before, "restored title not yet published");
    } else {
        assert!(baseline == before, "unnecessary rewrite on open");
    }
    let text = match stage {
        "draft" => DRAFT,
        "recover" => CANCEL,
        _ => CONFIRM,
    };
    type_in_dialog(file, cx, text, false);
    draw(file, cx);
    wait_for(file, cx, "draft on disk", |v| v.io.auto.staged()).await;
    if stage == "draft" {
        themes(file, cx, "recovery-draft");
    }
    file.update(cx, |v, _, cx| {
        let input = v.io.dialog.as_ref().unwrap().input.as_ref().unwrap();
        assert_eq!(input.read(cx).value(), text);
        assert_eq!(v.io.private.as_ref().unwrap().title(), expected);
    })
    .unwrap();
    assert!(
        fs::read(&path).unwrap() == baseline,
        "draft replaced source before Enter"
    );
    if stage == "draft" {
        fs::write(dir.join("ready"), []).unwrap();
        // Keep the text field active. The parent kills this process.
        cx.background_executor()
            .timer(Duration::from_secs(90))
            .await;
        panic!("parent never stopped the draft process");
    }
    let cancel = stage == "recover";
    AnyWindowHandle::from(file)
        .update(cx, |_, w, cx| {
            w.dispatch_keystroke(
                Keystroke::parse(if cancel { "escape" } else { "enter" }).unwrap(),
                cx,
            )
        })
        .unwrap();
    draw(file, cx);
    wait_for(file, cx, "discard or publish", |v| {
        v.io.dialog.is_none() && v.io.auto.saved()
    })
    .await;
    file.update(cx, |v, _, _| {
        assert_eq!(
            v.io.private.as_ref().unwrap().title(),
            if cancel { DRAFT } else { CONFIRM }
        );
    })
    .unwrap();
    assert_eq!(fs::read(&path).unwrap() == baseline, cancel);
    if !cancel {
        // A map action is autosaved once. Undo is another user edit and
        // needs to survive a restart too, including the latest note title.
        let original = file
            .update(cx, |v, w, cx| {
                v.act(Action::Close, w, cx);
                let scene = &mut v.maps[FOLDERS].scene;
                for n in &mut scene.nodes {
                    n.selected = n.id == "log";
                }
                let before = scene.nodes.iter().find(|n| n.id == "log").unwrap().pos;
                v.board
                    .run(
                        &mut v.maps[FOLDERS..],
                        0,
                        board::Command::Move {
                            target: board::DropAt::Free(p(37., 0.)),
                            leader: Some("log".into()),
                        },
                    )
                    .unwrap();
                cx.notify();
                before
            })
            .unwrap();
        draw(file, cx);
        for undo in [false, true] {
            if undo {
                AnyWindowHandle::from(file)
                    .update(cx, |_, w, cx| {
                        w.dispatch_keystroke(Keystroke::parse("ctrl-z").unwrap(), cx)
                    })
                    .unwrap();
                draw(file, cx);
            }
            wait_for(file, cx, "map autosave", |v| v.io.auto.saved()).await;
            let stored = workspace_file::load_file(&path, Some(PROJECT)).unwrap();
            let position = stored.file.maps[0]
                .scene
                .nodes
                .iter()
                .find(|n| n.id == "log")
                .unwrap()
                .pos;
            assert_eq!(
                position,
                if undo {
                    original
                } else {
                    original + p(37., 0.)
                }
            );
        }
    }
}
