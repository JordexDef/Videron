//! The stdio helper and desktop validate the same tool requests. Discovery is
//! advisory. The desktop independently enforces the grant on every write.
use crate::storage::{TaskEdit, TaskInput};
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json, value::RawValue};

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tool {
    Idea,
    Tasks,
}

#[derive(Debug, PartialEq)]
pub(super) struct Call {
    pub tool: Tool,
    pub offset: usize,
    pub scope: Option<String>,
    pub edit: Option<TaskEdit>,
}

// Optional fields may be absent, but null is not a request ID, object or scope.
fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request<'a> {
    jsonrpc: String,
    #[serde(borrow, default, deserialize_with = "present")]
    id: Option<&'a RawValue>,
    method: String,
    #[serde(borrow, default, deserialize_with = "present")]
    params: Option<&'a RawValue>,
}

// Deserialize each object directly from the wire so duplicate names, even
// escaped ones, cannot be silently replaced by the last key in a Value map.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Params<'a> {
    name: String,
    #[serde(borrow, default, deserialize_with = "present")]
    arguments: Option<&'a RawValue>,
    #[serde(borrow, default, deserialize_with = "present")]
    _meta: Option<&'a RawValue>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Arguments {
    #[serde(default)]
    offset: usize,
    #[serde(default, deserialize_with = "present")]
    scope: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Create<'a> {
    scope: String,
    #[serde(borrow)]
    tasks: Vec<&'a RawValue>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewTask {
    key: String,
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default, deserialize_with = "present")]
    weight: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Update {
    scope: String,
    key: String,
    #[serde(default, deserialize_with = "present")]
    status: Option<String>,
    #[serde(default, deserialize_with = "present")]
    weight: Option<f64>,
    #[serde(default, deserialize_with = "present")]
    result: Option<String>,
}

fn task_call(params: Params<'_>) -> Result<Call, &'static str> {
    const SCOPE: &str = "Use the scope returned by read_idea for the current grant.";
    let raw = params.arguments.ok_or(SCOPE)?;
    let (scope, edit) = match params.name.as_str() {
        "create_tasks" => {
            let args =
                object::<Create>(raw).ok_or("Expected scope from read_idea and a tasks array.")?;
            if !(1..=64).contains(&args.tasks.len()) {
                return Err("Supply 1 to 64 tasks.");
            }
            // Validate each object separately. A positional array must never
            // deserialize as a task, even when it happens to have four items.
            let mut tasks = Vec::with_capacity(args.tasks.len());
            for item in args.tasks {
                let t = object::<NewTask>(item).ok_or(
                    "Each task needs key and title. Only description and weight are optional.",
                )?;
                tasks.push(TaskInput {
                    key: t.key,
                    title: t.title,
                    description: t.description,
                    weight: t.weight.unwrap_or(1.0),
                });
            }
            (args.scope, TaskEdit::Create(tasks))
        }
        "update_task" => {
            let args = object::<Update>(raw).ok_or(
                "Expected scope from read_idea, key and optional status, result or weight.",
            )?;
            (
                args.scope,
                TaskEdit::Update {
                    key: args.key,
                    status: args.status,
                    weight: args.weight,
                    result: args.result,
                },
            )
        }
        _ => return Err("Unknown task operation."),
    };
    if scope.trim().is_empty() {
        return Err(SCOPE);
    }
    edit.validate()?;
    Ok(Call {
        tool: Tool::Tasks,
        offset: 0,
        scope: Some(scope),
        edit: Some(edit),
    })
}

fn object<'a, T: Deserialize<'a>>(raw: &'a RawValue) -> Option<T> {
    // Serde also accepts positional arrays for structs. MCP requires objects.
    if !raw.get().starts_with('{') {
        return None;
    }
    serde_json::from_str(raw.get()).ok()
}

fn request_id(input: &RawValue) -> Option<Value> {
    let s = input.get();
    match s.as_bytes().first()? {
        b'"' => serde_json::from_str::<String>(s).ok().map(Value::String),
        b'-' => s.parse::<i64>().ok().map(Value::from),
        b'0'..=b'9' => s.parse::<u64>().ok().map(Value::from),
        _ => None,
    }
}

fn tools(write: bool) -> Value {
    let tool = |name: &str, description: &str| {
        json!({
            "name":name,
            "description":description,
            "annotations":{"readOnlyHint":true},
            "inputSchema":{
                "type":"object","additionalProperties":false,
                "properties":{
                    "offset":{"type":"integer","minimum":0,"description":"Use nextOffset from the previous page, together with its scope."},
                    "scope":{"type":"string","minLength":1,"description":"Required for subsequent pages of the currently shared note."}
                }
            }
        })
    };
    let mut list = vec![
        tool(
            "read_idea",
            "Read the note shared by the user as Markdown, including tables and drawing geometry.",
        ),
        tool(
            "list_tasks",
            "List tasks of the shared note with their states and results.",
        ),
    ];
    if write {
        let key = json!({"type":"string","pattern":"^[a-zA-Z0-9_-]{1,64}$"});
        let weight = json!({"type":"number","exclusiveMinimum":0,"maximum":1000});
        let scope = json!({"type":"string","minLength":1,"description":"Use the scope from read_idea for this grant. A tasks page scope cannot authorize writes."});
        list.push(json!({
            "name":"create_tasks",
            "description":"Add linked task notes to the shared idea (up to 256 total). Reuse each task's key on retries. Requires task access and the scope returned by read_idea for this grant.",
            "annotations":{"readOnlyHint":false,"idempotentHint":true},
            "inputSchema":{
                "type":"object","additionalProperties":false,"required":["scope","tasks"],
                "properties":{
                    "scope":scope,
                    "tasks":{"type":"array","minItems":1,"maxItems":64,"items":{
                        "type":"object","additionalProperties":false,"required":["key","title"],
                        "properties":{
                            "key":key,
                            "title":{"type":"string","minLength":1,"maxLength":256},
                            "description":{"type":"string","maxLength":16000},
                            "weight":weight
                        }
                    }}
                }
            }
        }));
        list.push(json!({
            "name":"update_task",
            "description":"Report progress on a task by key. Include the result or evidence on completion. Requires task access and the scope returned by read_idea for this grant.",
            "annotations":{"readOnlyHint":false,"idempotentHint":true},
            "inputSchema":{
                "type":"object","additionalProperties":false,"required":["scope","key"],
                "properties":{
                    "scope":scope,
                    "key":key,
                    "status":{"type":"string","enum":["pending","working","blocked","done","cancelled"]},
                    "result":{"type":"string","maxLength":32000},
                    "weight":weight
                }
            }
        }));
    }
    json!({"tools":list})
}

fn initialize(params: Option<&RawValue>) -> Value {
    #[derive(Deserialize)]
    struct Init {
        #[serde(rename = "protocolVersion")]
        version: String,
    }
    let init = params.and_then(object::<Init>);
    let version = match init.as_ref().map(|p| p.version.as_str()) {
        Some(v @ ("2024-11-05" | "2025-03-26" | "2025-06-18" | "2025-11-25")) => v,
        _ => "2025-11-25",
    };
    json!({"protocolVersion":version,"serverInfo":{"name":"videron","version":"1"},"capabilities":{"tools":{}}})
}

fn error(id: &Value, code: i32, message: &str) -> Vec<u8> {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
        .to_string()
        .into_bytes()
}

fn success(id: &Value, result: Value) -> Vec<u8> {
    json!({"jsonrpc":"2.0","id":id,"result":result})
        .to_string()
        .into_bytes()
}

fn answer(id: &Value, result: Result<Value, &'static str>) -> Vec<u8> {
    let failed = result.is_err();
    let text = match result {
        Ok(value) => value.to_string(),
        Err(message) => message.to_owned(),
    };
    success(
        id,
        json!({"content":[{"type":"text","text":text}],"isError":failed}),
    )
}

fn dispatch(bytes: &[u8], write: bool, invoke: impl FnOnce(Call, &Value) -> Vec<u8>) -> Vec<u8> {
    let invalid = || error(&Value::Null, -32600, "Invalid request");
    let req: Request = match serde_json::from_slice(bytes) {
        Ok(request) => request,
        Err(e) if e.is_data() => return invalid(),
        Err(_) => return error(&Value::Null, -32700, "Invalid JSON"),
    };
    if !bytes.trim_ascii_start().starts_with(b"{") || req.jsonrpc != "2.0" || req.method.is_empty()
    {
        return invalid();
    }
    let notification = req
        .method
        .strip_prefix("notifications/")
        .is_some_and(|s| !s.is_empty());
    let objects = req.params.is_none_or(|p| p.get().starts_with('{'));
    let Some(raw) = req.id else {
        return if notification && objects {
            Vec::new()
        } else {
            invalid()
        };
    };
    let Some(id) = request_id(raw) else {
        return invalid();
    };
    if notification {
        return error(&id, -32600, "Notifications cannot have an ID");
    }
    if !objects {
        return error(&id, -32602, "Expected a params object");
    }
    match req.method.as_str() {
        "initialize" => success(&id, initialize(req.params)),
        "ping" => success(&id, json!({})),
        "tools/list" => success(&id, tools(write)),
        "tools/call" => {
            let Some(params) = req.params.and_then(object::<Params>) else {
                return error(&id, -32602, "Invalid tool call");
            };
            if params._meta.is_some_and(|m| !m.get().starts_with('{')) {
                return error(&id, -32602, "Expected a metadata object");
            }
            let tool = match params.name.as_str() {
                "read_idea" => Tool::Idea,
                "list_tasks" => Tool::Tasks,
                "create_tasks" | "update_task" => {
                    if !write {
                        return answer(
                            &id,
                            Err(
                                "No task access. Ask the user to allow task management in Videron.",
                            ),
                        );
                    }
                    return match task_call(params) {
                        Ok(call) => invoke(call, &id),
                        Err(e) => answer(&id, Err(e)),
                    };
                }
                _ => return error(&id, -32602, "Unknown tool"),
            };
            let args = match params.arguments {
                None => Arguments::default(),
                Some(raw) => match object::<Arguments>(raw) {
                    Some(args) => args,
                    None => {
                        return answer(
                            &id,
                            Err("Expected only a non-negative integer offset and a string scope."),
                        );
                    }
                },
            };
            if args.scope.as_deref().is_some_and(|s| s.trim().is_empty())
                || (args.offset != 0 && args.scope.is_none())
            {
                return answer(
                    &id,
                    Err("Provide the scope from the preceding page, or start again at offset 0."),
                );
            }
            invoke(
                Call {
                    tool,
                    offset: args.offset,
                    scope: args.scope,
                    edit: None,
                },
                &id,
            )
        }
        _ => error(&id, -32601, "Method not found"),
    }
}

pub(super) fn rpc(
    bytes: &[u8],
    write: bool,
    call: impl FnOnce(Call) -> Result<Value, &'static str>,
) -> Vec<u8> {
    dispatch(bytes, write, |request, id| answer(id, call(request)))
}

pub(super) fn relay(
    bytes: &[u8],
    advertise_tasks: bool,
    forward: impl FnOnce() -> Result<Vec<u8>, &'static str>,
) -> Vec<u8> {
    // Never wrap a complete reply in a second tool result or retry a failed
    // call against a newly shared note. Preserve one JSON object per line.
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Response<'a> {
        jsonrpc: String,
        #[serde(borrow)]
        id: &'a RawValue,
        #[serde(borrow)]
        result: Option<&'a RawValue>,
        #[serde(borrow)]
        error: Option<&'a RawValue>,
    }
    // Tool discovery is local. The desktop enforces the grant even when a
    // client bypasses discovery or requests a more permissive tool list.
    dispatch(bytes, advertise_tasks, |_, id| {
        let data = match forward() {
            Err(message) => return answer(id, Err(message)),
            Ok(reply) => reply,
        };
        if data.starts_with(b"{")
            && !data.contains(&b'\n')
            && !data.contains(&b'\r')
            && let Ok(reply) = serde_json::from_slice::<Response>(&data)
            && reply.jsonrpc == "2.0"
            && request_id(reply.id).as_ref() == Some(id)
            && (reply.result.is_some() ^ reply.error.is_some())
        {
            data
        } else {
            answer(id, Err("Invalid reply from Videron."))
        }
    })
}
