use super::*;

fn decoded(data: &[u8]) -> Value {
    assert!(!data.contains(&b'\n'));
    let value: Value = serde_json::from_slice(data).unwrap();
    assert_eq!(value["jsonrpc"], "2.0");
    assert_ne!(value.get("result").is_some(), value.get("error").is_some());
    value
}

fn local(data: &str) -> Value {
    let response = rpc(data.as_bytes(), true, |_| panic!("unexpected note access"));
    assert_eq!(
        response,
        relay(data.as_bytes(), true, || panic!("unexpected forwarding"))
    );
    decoded(&response)
}

fn request(params: &str) -> String {
    format!(r#"{{"jsonrpc":"2.0","id":9,"method":"tools/call","params":{params}}}"#)
}

#[test]
fn discovery_and_ping_never_need_a_grant() {
    for version in [
        "2024-11-05",
        "2025-03-26",
        "2025-06-18",
        "2025-11-25",
        "unknown",
    ] {
        let init = json!({"jsonrpc":"2.0","id":"init","method":"initialize","params":{
            "protocolVersion":version,"capabilities":{},"clientInfo":{"name":"client","version":"1"}
        }});
        let reply = local(&init.to_string());
        assert_eq!(reply["id"], "init");
        assert_eq!(
            reply["result"]["protocolVersion"],
            if version == "unknown" {
                "2025-11-25"
            } else {
                version
            }
        );
        assert_eq!(reply["result"]["capabilities"], json!({"tools":{}}));
        assert_eq!(reply["result"]["serverInfo"]["name"], "videron");
    }
    let discover = r#"{"jsonrpc":"2.0","id":0,"method":"tools/list"}"#;
    let tools = decoded(&rpc(discover.as_bytes(), false, |_| panic!()));
    assert_eq!(
        tools,
        decoded(&relay(discover.as_bytes(), false, || panic!()))
    );
    let list = tools["result"]["tools"].as_array().unwrap();
    assert_eq!(list.len(), 2);
    for (tool, name) in list.iter().zip(["read_idea", "list_tasks"]) {
        assert_eq!(tool["name"], name);
        assert_eq!(tool["annotations"]["readOnlyHint"], true);
        assert_eq!(tool["inputSchema"]["additionalProperties"], false);
        assert_eq!(tool["inputSchema"]["properties"]["offset"]["minimum"], 0);
        assert_eq!(tool["inputSchema"]["properties"]["scope"]["type"], "string");
    }
    // Paired clients often cache this first list for their entire lifetime.
    let paired = local(discover);
    let all = paired["result"]["tools"].as_array().unwrap();
    assert_eq!(all.len(), 4);
    assert_eq!(all[..2], list[..]);
    for (tool, name) in all[2..].iter().zip(["create_tasks", "update_task"]) {
        assert_eq!(tool["name"], name);
        assert_eq!(tool["annotations"]["readOnlyHint"], false);
        assert!(tool["description"].as_str().unwrap().contains("read_idea"));
        let schema = &tool["inputSchema"];
        assert_eq!(schema["additionalProperties"], false);
        assert!(
            schema["required"]
                .as_array()
                .unwrap()
                .contains(&json!("scope"))
        );
        assert_eq!(schema["properties"]["scope"]["minLength"], 1);
        assert!(schema["properties"].get("offset").is_none());
    }
    let batch = &all[2]["inputSchema"]["properties"]["tasks"];
    assert_eq!(batch["minItems"], 1);
    assert_eq!(batch["maxItems"], 64);
    assert_eq!(batch["items"]["additionalProperties"], false);
    assert_eq!(batch["items"]["required"], json!(["key", "title"]));
    let update = &all[3]["inputSchema"]["properties"];
    assert_eq!(update["weight"]["exclusiveMinimum"], 0);
    assert_eq!(update["weight"]["maximum"], 1000);
    assert_eq!(update["result"]["maxLength"], 32000);
    let ping = local(r#"{"jsonrpc":"2.0","id":-5,"method":"ping"}"#);
    assert_eq!(ping["result"], json!({}));
    assert_eq!(ping["id"], -5);
    let notification = br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;
    assert!(rpc(notification, false, |_| panic!()).is_empty());
    assert!(relay(notification, true, || panic!()).is_empty());
}

#[test]
fn rejects_malformed_messages_and_invalid_ids_before_reading() {
    assert_eq!(local("{")["error"]["code"], -32700);
    for input in [
        r#"[]"#,
        r#"{}"#,
        r#"{"jsonrpc":"1.0","method":"ping","id":1}"#,
        r#"{"jsonrpc":"2.0","method":"tools/call"}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized","id":null}"#,
        r#"{"jsonrpc":"2.0","method":"tools/call","id":1,"id":2}"#,
    ] {
        assert_eq!(local(input)["error"]["code"], -32600);
    }
    for id in [
        "null",
        "1.5",
        "false",
        "[]",
        "{}",
        r#"{"$serde_json::private::Number":"5"}"#,
    ] {
        let msg = format!(r#"{{"jsonrpc":"2.0","method":"ping","id":{id}}}"#);
        let reply = local(&msg);
        assert_eq!(reply["error"]["code"], -32600);
        assert!(reply["id"].is_null());
    }
    assert_eq!(
        local(r#"{"jsonrpc":"2.0","id":7,"method":"resources/list"}"#)["error"]["code"],
        -32601
    );
}

#[test]
fn tools_cannot_select_a_note_and_pages_require_scope() {
    for params in [
        "null",
        r#"["read_idea"]"#,
        r#"{"name":"read_idea","noteId":"other"}"#,
        r#"{"name":"unknown"}"#,
        r#"{"name":"read_idea","_meta":false}"#,
        r#"{"name":"list_tasks","name":"read_idea"}"#,
    ] {
        assert_eq!(local(&request(params))["error"]["code"], -32602);
    }
    for args in [
        "null",
        "[]",
        r#"{"offset":2}"#,
        r#"{"offset":-1}"#,
        r#"{"offset":1.5}"#,
        r#"{"scope":""}"#,
        r#"{"scope":null}"#,
        r#"{"scope":42}"#,
        r#"{"offset":1,"Offset":0}"#,
        r#"{"offset":1,"\u006fffset":0}"#,
        r#"{"noteId":"private"}"#,
        r#"{"_meta":{}}"#,
        r#"{"offset":"0"}"#,
    ] {
        let params = format!(r#"{{"name":"read_idea","arguments":{args}}}"#);
        assert_eq!(
            local(&request(&params))["result"]["isError"],
            true,
            "{args}"
        );
    }
    for name in ["create_tasks", "update_task"] {
        let params = json!({"name":name,"arguments":{}});
        assert_eq!(
            local(&request(&params.to_string()))["result"]["isError"],
            true
        );
    }
}

#[test]
fn read_calls_and_relay_preserve_one_envelope_and_utf8() {
    for (params, tool, offset, scope) in [
        (r#"{"name":"read_idea"}"#, Tool::Idea, 0, None),
        (
            r#"{"name":"list_tasks","arguments":{"scope":"abc","offset":12},"_meta":{"progressToken":7}}"#,
            Tool::Tasks,
            12,
            Some("abc".into()),
        ),
    ] {
        let request = request(params);
        let data = request.as_bytes();
        let page = json!({"text":"Заметка\nстрока 2","scope":"abc"});
        let reply = rpc(data, false, |call| {
            assert_eq!(
                call,
                Call {
                    tool,
                    offset,
                    scope,
                    edit: None,
                }
            );
            Ok(page.clone())
        });
        let value = decoded(&reply);
        assert_eq!(value["id"], 9);
        assert_eq!(value["result"]["isError"], false);
        assert_eq!(
            value["result"]["content"][0],
            json!({"type":"text","text":page.to_string()})
        );
        assert_eq!(relay(data, true, || Ok(reply.clone())), reply);
        let denied = rpc(data, false, |_| Err("Access ended"));
        assert_eq!(decoded(&denied)["result"]["isError"], true);
        assert_eq!(relay(data, true, || Err("Access ended")), denied);
        for bad in [
            br#"{"jsonrpc":"2.0","id":4,"result":{}}"#.to_vec(),
            [reply.as_slice(), b"\n", reply.as_slice()].concat(),
            b"not-json".to_vec(),
        ] {
            assert_eq!(
                decoded(&relay(data, true, || Ok(bad)))["result"]["isError"],
                true
            );
        }
    }
}

#[test]
fn cached_write_tools_require_actual_task_permission() {
    let queries = [
        (
            json!({"name":"create_tasks","arguments":{
                "scope":"current","tasks":[
                    {"key":"A_1","title":"Собрать план"},
                    {"key":"A-2","title":"Проверить","description":"Два этапа","weight":0.5}
                ]
            }}),
            TaskEdit::Create(vec![
                TaskInput {
                    key: "A_1".into(),
                    title: "Собрать план".into(),
                    description: String::new(),
                    weight: 1.0,
                },
                TaskInput {
                    key: "A-2".into(),
                    title: "Проверить".into(),
                    description: "Два этапа".into(),
                    weight: 0.5,
                },
            ]),
        ),
        (
            json!({"name":"update_task","arguments":{
                "scope":"current","key":"A-2","status":"done","result":"Готово 🌍","weight":1000
            }}),
            TaskEdit::Update {
                key: "A-2".into(),
                status: Some("done".into()),
                result: Some("Готово 🌍".into()),
                weight: Some(1000.),
            },
        ),
        (
            json!({"name":"update_task","arguments":{
                "scope":"current","key":"A-2","status":"working"
            }}),
            TaskEdit::Update {
                key: "A-2".into(),
                status: Some("working".into()),
                result: None,
                weight: None,
            },
        ),
    ];
    for (params, edit) in queries {
        let request = request(&params.to_string());
        let bytes = request.as_bytes();
        let denied = relay(bytes, true, || {
            Ok(rpc(bytes, false, |_| {
                panic!("executed a write in read mode")
            }))
        });
        assert_eq!(decoded(&denied)["result"]["isError"], true);
        let allowed = relay(bytes, true, || {
            Ok(rpc(bytes, true, |call| {
                assert_eq!(
                    call,
                    Call {
                        tool: Tool::Tasks,
                        offset: 0,
                        scope: Some("current".to_owned()),
                        edit: Some(edit)
                    }
                );
                Ok(json!({"access":"tasks"}))
            }))
        });
        assert_eq!(decoded(&allowed)["result"]["isError"], false);
    }
}

#[test]
fn writes_reject_missing_scope_unknown_duplicate_and_non_object_fields() {
    for args in [
        r#"{"tasks":[{"key":"x","title":"ok"}]}"#,
        r#"{"scope":"  ","tasks":[{"key":"x","title":"ok"}]}"#,
        r#"{"scope":"s","scope":"t","tasks":[{"key":"x","title":"ok"}]}"#,
        r#"{"scope":"s","tasks":[{"key":"x","title":"ok"}],"rootId":"other"}"#,
        r#"{"scope":"s","tasks":[{"key":"x","title":"ok","id":"other"}]}"#,
        r#"{"scope":"s","tasks":[{"key":"x","title":"ok","status":"done"}]}"#,
        r#"{"scope":"s","tasks":[{"key":"x","title":"ok","\u006bey":"y"}]}"#,
        r#"{"scope":"s","tasks":[{"key":"x","title":"ok"},{"key":"x","title":"duplicate"}]}"#,
        r#"{"scope":"s","tasks":[{"key":"x","title":"ok","weight":null}]}"#,
        r#"{"scope":"s","tasks":[{"key":"x","title":"ok","description":null}]}"#,
        r#"{"scope":"s","tasks":[{"key":"x","title":"  "}]}"#,
        r#"{"scope":"s","tasks":[["x","ok","content",1]]}"#,
        r#"{"scope":"s","tasks":[]}"#,
    ] {
        let params = format!(r#"{{"name":"create_tasks","arguments":{args}}}"#);
        assert_eq!(
            local(&request(&params))["result"]["isError"],
            true,
            "{args}"
        );
    }
    for args in [
        r#"{"key":"x","status":"done"}"#,
        r#"{"scope":null,"key":"x","status":"done"}"#,
        r#"{"scope":"s","key":"x","status":null}"#,
        r#"{"scope":"s","key":"x","weight":null}"#,
        r#"{"scope":"s","key":"x","result":null}"#,
        r#"{"scope":"s","key":"x","title":"rewrite"}"#,
        r#"{"scope":"s","key":"x","offset":0}"#,
        r#"{"scope":"s","key":"x","noteId":"other"}"#,
        r#"{"scope":"s","key":"x","weight":1e500}"#,
        r#"{"scope":"s","key":"x","weight":0}"#,
        r#"{"scope":"s","key":"x","weight":1000.1}"#,
        r#"{"scope":"s","key":"x","status":"unknown"}"#,
        r#"{"scope":"s","key":"../z","status":"blocked"}"#,
        r#"{"scope":"s","key":"x","result":"a","result":"b"}"#,
    ] {
        let params = format!(r#"{{"name":"update_task","arguments":{args}}}"#);
        assert_eq!(
            local(&request(&params))["result"]["isError"],
            true,
            "{args}"
        );
    }
    let tasks = (0..65)
        .map(|i| json!({"key":i.to_string(),"title":"ok"}))
        .collect::<Vec<_>>();
    for params in [
        json!({"name":"create_tasks","arguments":{"scope":"s","tasks":tasks}}),
        json!({"name":"create_tasks","arguments":{"scope":"s","tasks":[{"key":"x","title":"🌍".repeat(129)}]}}),
        json!({"name":"create_tasks","arguments":{"scope":"s","tasks":[{"key":"x","title":"ok","description":"🌍".repeat(8001)}]}}),
        json!({"name":"update_task","arguments":{"scope":"s","key":"x","result":"🌍".repeat(16001)}}),
    ] {
        assert_eq!(
            local(&request(&params.to_string()))["result"]["isError"],
            true
        );
    }
}
