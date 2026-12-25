// Feed the exact clipboard payload to the real stdio helper, without
// touching the user's clipboard or printing the per-device credential.
thread_local! {
    static MCP_CONFIG: RefCell<Option<String>>=const{RefCell::new(None)};
}

pub(super) fn capture_mcp_config(s: String) {
    MCP_CONFIG.with(|c| c.replace(Some(s)));
}

async fn mcp_checks(h: WindowRef, cx: &mut AsyncApp, stage: &str) {
    use crate::mcp_ui::Action as Agent;
    use serde_json::{Value, json};
    use std::{
        io::{BufRead, BufReader, Write},
        process::{Command, Stdio},
    };
    type Pipe = async_channel::Sender<(Value, async_channel::Sender<Value>)>;
    fn launch_mcp() -> Pipe {
        let config: Value = MCP_CONFIG.with(|c| serde_json::from_str(&c.take().unwrap()).unwrap());
        let params = &config["mcpServers"]["videron"];
        let mut cmd = Command::new(params["command"].as_str().unwrap());
        for arg in params["args"].as_array().unwrap() {
            cmd.arg(arg.as_str().unwrap());
        }
        for (k, v) in params["env"].as_object().unwrap() {
            cmd.env(k, v.as_str().unwrap());
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut out = BufReader::new(child.stdout.take().unwrap());
        let mut input = child.stdin.take().unwrap();
        let (tx, rx) = async_channel::bounded::<(Value, async_channel::Sender<Value>)>(1);
        std::thread::spawn(move || {
            while let Ok((message, reply)) = rx.recv_blocking() {
                writeln!(input, "{message}").unwrap();
                input.flush().unwrap();
                let mut line = String::new();
                assert!(out.read_line(&mut line).unwrap() > 0);
                assert!(!line.contains("PRIVATE_SENTINEL"));
                reply
                    .send_blocking(serde_json::from_str(&line).unwrap())
                    .unwrap();
            }
            drop(input);
            assert!(child.wait().unwrap().success());
        });
        tx
    }
    async fn rpc(peer: &Pipe, method: &str, params: Value) -> Value {
        let (tx, rx) = async_channel::bounded(1);
        peer.send((
            json!({"jsonrpc":"2.0","id":9,"method":method,"params":params}),
            tx,
        ))
        .await
        .unwrap();
        let data = rx.recv().await.unwrap();
        assert_eq!(data["id"], 9);
        data["result"].clone()
    }
    async fn invoke(peer: &Pipe, name: &str, args: Value, ok: bool) -> Value {
        let result = rpc(peer, "tools/call", json!({"name":name,"arguments":args})).await;
        assert_eq!(
            result["isError"],
            !ok,
            "{name}: {}",
            if ok {
                result["content"][0]["text"].as_str().unwrap_or("malformed")
            } else {
                "unexpected success"
            }
        );
        if ok {
            serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap()
        } else {
            Value::Null
        }
    }
    async fn loaded(h: WindowRef, cx: &mut AsyncApp) {
        wait_for(h, cx, "MCP clients", |v| {
            v.library.agents.as_ref().is_some_and(|p| !p.busy)
        })
        .await;
    }
    async fn grant(h: WindowRef, cx: &mut AsyncApp, theme: &str) {
        click_filter(h, cx, "agent-share-0");
        if !theme.is_empty() {
            filter_snapshot(h, cx, &format!("mcp-confirm-{theme}"));
        }
        click_filter(h, cx, "agent-confirm");
        wait_for(h, cx, "MCP listening", |v| {
            v.library
                .shared_note
                .as_ref()
                .is_some_and(|a| a.grant.is_some())
        })
        .await;
    }
    async fn grant_tasks(h: WindowRef, cx: &mut AsyncApp, theme: &str) {
        click_filter(h, cx, "agent-share-0");
        h.read_with(cx, |v, _| {
            assert!(!v.library.agents.as_ref().unwrap().tasks)
        })
        .unwrap();
        click_filter(h, cx, "agent-tasks");
        if !theme.is_empty() {
            filter_snapshot(h, cx, &format!("mcp-tasks-{theme}"));
        }
        click_filter(h, cx, "agent-confirm");
        wait_for(h, cx, "MCP task permission", |v| {
            v.library
                .shared_note
                .as_ref()
                .is_some_and(|a| a.tasks && a.grant.is_some())
        })
        .await;
    }
    fn create(scope: &Value, key: &str) -> Value {
        let title = if key == "dark" {
            "Купить билеты"
        } else {
            "Выбрать отель"
        };
        json!({"scope":scope,"tasks":[{"key":key,"title":title,"description":"Даты и условия","weight":2}]})
    }
    fn change(scope: &Value, key: &str, status: &str) -> Value {
        json!({"scope":scope,"key":key,"status":status,"weight":3,"result":"Готово"})
    }
    async fn open_map(h: WindowRef, cx: &mut AsyncApp) {
        h.update(cx, |v, _, cx| {
            for n in &mut v.scene_mut().nodes {
                n.selected = n.id == "plan";
            }
            cx.notify();
        })
        .unwrap();
        click_filter(h, cx, "map-mcp");
        h.read_with(cx, |v, _| {
            assert!(v.library.agents.is_some(), "map did not open MCP")
        })
        .unwrap();
        loaded(h, cx).await;
    }
    if stage == "mcp-vault" {
        let id = h
            .update(cx, |v, _, _| {
                let store = v.io.store.as_ref().unwrap();
                assert!(store.encrypted());
                assert!(!store.mcp_allowed("log"));
                v.scene_mut()
                    .nodes
                    .iter()
                    .find(|n| n.title == "Shared vault idea")
                    .unwrap()
                    .id
                    .clone()
            })
            .unwrap();
        catalog(h, cx, Catalog::Agent(Agent::Open(Some(id))));
        loaded(h, cx).await;
        click_filter(h, cx, "agent-add");
        enter_name(h, cx, "Vault test");
        click_filter(h, cx, "agent-register");
        loaded(h, cx).await;
        let peer = launch_mcp();
        grant_tasks(h, cx, "").await;
        let page = invoke(&peer, "read_idea", json!({}), true).await;
        assert!(
            page["text"]
                .as_str()
                .unwrap()
                .contains("vault-read-sentinel")
        );
        let created = invoke(&peer, "create_tasks", create(&page["scope"], "hotel"), true).await;
        assert_eq!(created["total"], 1);
        let done = invoke(
            &peer,
            "update_task",
            change(&page["scope"], "hotel", "done"),
            true,
        )
        .await;
        assert_eq!(done["tasks"][0]["status"], "done");
        #[cfg(windows)]
        assert!(cx.update(|cx| session::simulate_lock(cx)));
        #[cfg(not(windows))]
        cx.update(|cx| session::lock_all(cx));
        wait_for(h, cx, "encrypted lock revokes MCP", |v| {
            v.shielded()
                && v.io.store.is_none()
                && v.library.shared_note.is_none()
                && v.library.agents.is_none()
        })
        .await;
        invoke(&peer, "read_idea", json!({}), false).await;
        invoke(
            &peer,
            "update_task",
            change(&page["scope"], "hotel", "working"),
            false,
        )
        .await;
        invoke(
            &peer,
            "create_tasks",
            create(&page["scope"], "other"),
            false,
        )
        .await;
        return;
    }
    if stage == "mcp-exit" {
        open_map(h, cx).await;
        grant(h, cx, "").await;
        return;
    }
    if stage == "mcp-return" {
        h.update(cx, |v, _, cx| {
            assert!(v.library.shared_note.is_none());
            v.open_catalog(cx)
        })
        .unwrap();
        catalog(h, cx, Catalog::Security);
        click_filter(h, cx, "agent-settings");
        h.read_with(cx, |v, _| {
            assert!(v.library.agents.is_some(), "settings did not open MCP")
        })
        .unwrap();
        loaded(h, cx).await;
        h.read_with(cx, |v, _| {
            assert_eq!(v.library.agents.as_ref().unwrap().clients.len(), 1)
        })
        .unwrap();
        click_filter(h, cx, "agent-copy-0");
        loaded(h, cx).await;
        let peer = launch_mcp();
        invoke(&peer, "read_idea", json!({}), false).await;
        press(h, cx, "escape");
        press(h, cx, "escape");
        press(h, cx, "escape");
        h.read_with(cx, |v, _| assert!(!v.access.menu)).unwrap();
        visit_undo_note(h, cx, "plan");
        cx.background_executor()
            .timer(Duration::from_millis(220))
            .await;
        click_filter(h, cx, "ed-mcp");
        loaded(h, cx).await;
        grant(h, cx, "").await;
        invoke(&peer, "read_idea", json!({}), true).await;
        click_filter(h, cx, "agent-forget-0");
        click_filter(h, cx, "agent-confirm");
        loaded(h, cx).await;
        h.read_with(cx, |v, _| {
            assert!(v.library.agents.as_ref().unwrap().clients.is_empty())
        })
        .unwrap();
        invoke(&peer, "read_idea", json!({}), false).await;
        return;
    }
    open_map(h, cx).await;
    click_filter(h, cx, "agent-add");
    enter_name(h, cx, "Studio");
    click_filter(h, cx, "agent-register");
    loaded(h, cx).await;
    let peer = launch_mcp();
    assert_eq!(
        rpc(&peer, "initialize", json!({"protocolVersion":"2025-06-18"})).await["protocolVersion"],
        "2025-06-18"
    );
    assert_eq!(
        rpc(&peer, "tools/list", json!({})).await["tools"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    invoke(&peer, "read_idea", json!({}), false).await;
    click_filter(h, cx, "agent-add");
    enter_name(h, cx, "Notebook");
    click_filter(h, cx, "agent-register");
    loaded(h, cx).await;
    let second = launch_mcp();
    let mut previous = Value::Null;
    for theme in ["light", "dark"] {
        h.update(cx, |v, _, cx| {
            v.dark = Some(theme == "dark");
            cx.notify()
        })
        .unwrap();
        grant(h, cx, theme).await;
        invoke(&second, "read_idea", json!({}), false).await;
        if !previous.is_null() {
            invoke(
                &peer,
                "read_idea",
                json!({"offset":30000,"scope":previous}),
                false,
            )
            .await;
        }
        let first = invoke(&peer, "read_idea", json!({}), true).await;
        assert_eq!(first["access"], "read");
        assert!(
            first["text"]
                .as_str()
                .unwrap()
                .contains("Маршрут по островам")
        );
        assert_eq!(first["nextOffset"], 30000);
        previous = first["scope"].clone();
        let last = invoke(
            &peer,
            "read_idea",
            json!({"offset":first["nextOffset"],"scope":previous}),
            true,
        )
        .await;
        assert!(last["text"].as_str().unwrap().contains("остров 🌊"));
        let tasks = invoke(&peer, "list_tasks", json!({}), true).await;
        assert_eq!(tasks["tasks"].as_array().unwrap().len(), 6);
        let end = invoke(
            &peer,
            "list_tasks",
            json!({"offset":6,"scope":previous}),
            true,
        )
        .await;
        let total = if theme == "light" { 7 } else { 8 };
        assert_eq!(end["tasks"].as_array().unwrap().len(), total - 6);
        invoke(&peer, "create_tasks", create(&previous, theme), false).await;
        invoke(
            &peer,
            "update_task",
            change(&previous, "step1", "done"),
            false,
        )
        .await;
        assert!(end["nextOffset"].is_null());
        filter_snapshot(h, cx, &format!("mcp-{theme}"));
        press(h, cx, "escape");
        invoke(&peer, "list_tasks", json!({}), true).await;
        h.read_with(cx, |v, _| assert!(!v.access.menu, "escape must close MCP"))
            .unwrap();
        click_filter(h, cx, "agent-access");
        h.read_with(cx, |v, _| {
            assert!(v.library.agents.is_some(), "header did not open MCP")
        })
        .unwrap();
        loaded(h, cx).await;
        grant_tasks(h, cx, theme).await;
        invoke(&peer, "create_tasks", create(&previous, theme), false).await;
        let listing = invoke(&peer, "list_tasks", json!({}), true).await;
        invoke(
            &peer,
            "create_tasks",
            create(&listing["scope"], theme),
            false,
        )
        .await;
        let fresh = invoke(&peer, "read_idea", json!({}), true).await;
        assert_eq!(fresh["access"], "tasks");
        let scope = &fresh["scope"];
        invoke(&second, "create_tasks", create(scope, theme), false).await;
        for _ in 0..2 {
            let created = invoke(&peer, "create_tasks", create(scope, theme), true).await;
            assert_eq!(created["total"], total + 1);
        }
        for state in ["working", "done"] {
            invoke(&peer, "update_task", change(scope, theme, state), true).await;
            let page = invoke(&peer, "list_tasks", json!({"offset":6,"scope":scope}), true).await;
            let item = &page["tasks"][total - 6];
            assert_eq!(item["key"], theme);
            assert_eq!(item["status"], state);
            assert_eq!(item["weight"], 3);
            assert_eq!(item["result"], "Готово");
            h.read_with(cx, |v, _| {
                assert!(v.scene().nodes.iter().any(|n| n.id == item["id"]))
            })
            .unwrap();
        }
        filter_snapshot(h, cx, &format!("mcp-active-{theme}"));
        click_filter(h, cx, "agent-stop");
        invoke(&peer, "update_task", change(scope, theme, "working"), false).await;
        invoke(&peer, "read_idea", json!({}), false).await;
        press(h, cx, "escape");
        open_map(h, cx).await;
    }
    grant(h, cx, "").await;
    click_filter(h, cx, "agent-share-1");
    click_filter(h, cx, "agent-confirm");
    wait_for(h, cx, "replace access", |v| {
        v.library
            .shared_note
            .as_ref()
            .is_some_and(|a| a.grant.is_some() && a.client.name == "Notebook")
    })
    .await;
    invoke(&peer, "read_idea", json!({}), false).await;
    invoke(&second, "read_idea", json!({}), true).await;
    click_filter(h, cx, "agent-forget-1");
    click_filter(h, cx, "agent-confirm");
    loaded(h, cx).await;
    invoke(&second, "read_idea", json!({}), false).await;
    grant(h, cx, "").await;
    press(h, cx, "escape");
    for space in ["office", "personal"] {
        h.update(cx, |v, _, cx| v.switch_inline(space.into(), cx))
            .unwrap();
        wait_for(h, cx, space, |v| {
            v.io.store.as_ref().and_then(|s| s.active()) == Some(space)
        })
        .await;
        invoke(&peer, "read_idea", json!({}), false).await;
    }
    catalog(h, cx, Catalog::Agent(Agent::Open(Some("plan".into()))));
    loaded(h, cx).await;
    grant(h, cx, "").await;
    invoke(&peer, "read_idea", json!({}), true).await;
    #[cfg(windows)]
    assert!(cx.update(|cx| session::simulate_lock(cx)));
    #[cfg(not(windows))]
    cx.update(|cx| session::lock_all(cx));
    wait_for(h, cx, "lock revocation", |v| {
        v.library.shared_note.is_none() && v.library.agents.is_none()
    })
    .await;
    invoke(&peer, "list_tasks", json!({}), false).await;
}
