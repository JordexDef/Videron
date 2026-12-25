//! Trusted WebKit document and bounded JSON pipes. No document paths, URLs,
//! JavaScript expressions or extension HTML are accepted as transport commands.
use base64::prelude::*;
use std::io::{BufRead, Read};

pub(super) const TO_APP: usize = 2 * 1024 * 1024;
pub(super) const TO_VIEW: usize = 32 * 1024 * 1024;
pub(super) const HOST: &str = include_str!("host.html");
pub(super) const RULES: &str = r#"[
 {"trigger":{"url-filter":".*"},"action":{"type":"block"}},
 {"trigger":{"url-filter":"^about:blank$"},"action":{"type":"ignore-previous-rules"}},
 {"trigger":{"url-filter":"^about:srcdoc$"},"action":{"type":"ignore-previous-rules"}},
 {"trigger":{"url-filter":"^data:image/","resource-type":["image"]},"action":{"type":"ignore-previous-rules"}}
]"#;

pub(super) fn document(nonce: &str) -> String {
    // WebKit exposes messageHandlers in subframes too. Only the trusted,
    // top-level wrapper has the per-process token. The sandboxed srcdoc
    // receives a MessagePort, never this transport or its token.
    let bridge = r#"const native = (() => {
      const prefix = 'TOKEN:';
      let receiver;
      // Defence in depth after the grant-aware Rust projection. Check the
      // already decoded value in this trusted document, before MessagePort
      // cloning. Never forward a raw record, cached preview or arbitrary
      // nested object if the shape of the sender changes.
      const strings = x => typeof x === 'string';
      const scalar = x => x == null || ['string','number','boolean'].includes(typeof x);
      const noteKinds = ['text','canvas','data'];
      const ordinary = entry => entry.type === undefined || noteKinds.includes(entry.type);
      const style = ['shape','icon','color','radius','badgeSize','leftIcon','rightIcon'];
      const folder = ['id','name','color','parentId'];
      const note = ['id','title','type','areaId','pinned','opens','weight','x','y'];
      const result = ['id','title','type','text'];
      function record(item, names, nested) {
        if (!item || typeof item !== 'object' || Array.isArray(item)) return false;
        for (const key of Object.keys(item)) {
          if (names.includes(key)) {
            if (!scalar(item[key])) return false;
          } else if (!nested || !nested(key, item[key])) return false;
        }
        return true;
      }
      function metadata(key, value) {
        if (key === 'appearance') return record(value, style);
        if (key === 'tags' || key === 'links') return Array.isArray(value) && value.every(strings);
        return false;
      }
      function approved(data) {
        switch (data?.type) {
          case 'videron:init':
            return record(data, ['type','html','theme']) && strings(data.html);
          case 'videron:theme':
            return record(data, ['type','theme']);
          case 'videron:command':
            return record(data, ['type','id','noteId']);
          case 'videron:response':
            return record(data, ['type','requestId','error'], (key, value) =>
              key === 'result' && record(value, result) && ordinary(value));
          case 'videron:data':
            return record(data, ['type','apiVersion','language'], (key, rows) =>
              Array.isArray(rows) && (key === 'areas' ? rows.every(a => record(a, folder)) :
                key === 'notes' && rows.every(n => record(n, note, metadata) && ordinary(n))));
          default:
            return false;
        }
      }
      Object.defineProperty(window, 'videronInput', { value: encoded => {
        const binary = atob(encoded);
        const bytes = new Uint8Array(binary.length);
        for (let i=0; i<binary.length; i++) bytes[i] = binary.charCodeAt(i);
        const data = JSON.parse(new TextDecoder('utf-8', {fatal:true}).decode(bytes));
        if (!approved(data)) {
          native.postMessage({type:'videron:error'});
          return;
        }
        receiver({data});
      }});
      return Object.freeze({
        addEventListener(type, cb) { if (type === 'message') receiver = cb; },
        postMessage(data) {
          const raw = JSON.stringify(data);
          const safe = raw.length <= 2097152 ? raw : '{"type":"videron:error"}';
          window.webkit.messageHandlers.videron.postMessage(prefix + safe);
        }
      });
    })();"#
        .replace("TOKEN", nonce);
    let restrict = r#"function bootstrap() {
      for (const name of ['copy','paste','cut','drop','dragstart','dragover','contextmenu']) {
        addEventListener(name, e => { e.preventDefault(); e.stopImmediatePropagation(); }, true);
      }
      // Block APIs that can bypass the DOM copy/paste event handlers.
      for (const name of ['clipboard','share','canShare']) {
        for (const target of [Navigator.prototype, navigator]) {
          Object.defineProperty(target, name, {value:undefined, configurable:false});
        }
      }
      window.open = () => null;
      window.print = () => {};
    "#;
    HOST.replace("const native = window.chrome.webview;", &bridge)
        .replace("function bootstrap() {", restrict)
        .replace(
            "frame.referrerPolicy = 'no-referrer';",
            r#"frame.referrerPolicy = 'no-referrer';
               frame.setAttribute('allow', "camera 'none'; microphone 'none'; geolocation 'none'; display-capture 'none'; clipboard-read 'none'; clipboard-write 'none'; web-share 'none'");"#,
        )
        .replace(
            "<meta charset=\"utf-8\">",
            "<meta charset=\"utf-8\"><meta http-equiv=\"x-dns-prefetch-control\" content=\"off\">",
        )
}

pub(super) fn read(input: &mut impl BufRead, max: usize) -> Option<String> {
    let mut line = String::new();
    input.take(max as u64 + 1).read_line(&mut line).ok()?;
    if !line.ends_with('\n') {
        return None;
    }
    line.pop();
    (line.starts_with('{') && line.ends_with('}') && !line.contains(['\r', '\0'])).then_some(line)
}

pub(super) fn event<'a>(raw: &'a str, token: &str) -> Option<&'a str> {
    let payload = raw.strip_prefix(token)?.strip_prefix(':')?;
    if payload.len() > TO_APP || payload.contains(['\0', '\r', '\n']) {
        return None;
    }
    let parsed = serde_json::from_str::<serde_json::Value>(payload).ok()?;
    match parsed["type"].as_str()? {
        "videron:host-ready" | "videron:ready" | "videron:request" | "videron:open-note"
        | "videron:back" | "videron:error" => Some(payload),
        _ => None,
    }
}

pub(super) fn script(payload: &str) -> String {
    format!("window.videronInput('{}')", BASE64_STANDARD.encode(payload))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn untrusted_frame_cannot_send_direct_host_messages_or_escape_a_frame() {
        let token = "8f".repeat(32);
        let doc = document(&token);
        assert!(doc.contains("sandbox','allow-scripts'"));
        assert!(!doc.contains("allow-same-origin"));
        assert!(doc.contains("connect-src 'none'"));
        assert!(doc.contains("x-dns-prefetch-control"));
        assert!(doc.contains("clipboard-read 'none'"));
        assert!(doc.contains("clipboard-write 'none'"));
        assert!(doc.contains("if (!approved(data))"));
        assert!(doc.contains("Navigator.prototype"));
        assert!(!doc.contains("window.chrome.webview"));
        assert_eq!(doc.matches(&token).count(), 1);
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(RULES).unwrap()[0]["action"]["type"],
            "block"
        );
        let body = r#"{"type":"videron:ready"}"#;
        assert_eq!(event(&format!("{token}:{body}"), &token), Some(body));
        for raw in [
            body.into(),
            format!("wrong:{body}"),
            format!("{token}:{{\"type\":\"videron:init\"}}"),
            format!("{token}:{body}\n{body}"),
            format!("{token}:{}", "x".repeat(TO_APP + 1)),
        ] {
            assert!(event(&raw, &token).is_none());
        }
        let payload = r#"{"type":"videron:init","html":"'); window.print(); // </script>"}"#;
        let js = script(payload);
        assert!(!js.contains("print"));
        let encoded = js
            .strip_prefix("window.videronInput('")
            .unwrap()
            .strip_suffix("')")
            .unwrap();
        assert_eq!(BASE64_STANDARD.decode(encoded).unwrap(), payload.as_bytes());
    }

    #[test]
    #[ignore = "local Node 18+ to test the trusted bridge only, no browser or clipboard"]
    fn webkit_projection_rejects_private_blocks_before_forwarding() {
        let doc = document("fixture");
        let start = doc.find("const native = (() => {").unwrap();
        let end = doc.find("const frame = document.createElement").unwrap();
        let bridge = &doc[start..end];
        let probe = r#"
          const received = [], refused = [];
          const window = {webkit:{messageHandlers:{videron:{postMessage:m => refused.push(m)}}}};
          BRIDGE
          native.addEventListener('message', e => received.push(e.data));
          const send = data => window.videronInput(Buffer.from(JSON.stringify(data)).toString('base64'));
          const visible = {id:'1', title:'План', type:'text', areaId:null, pinned:true, opens:1,
            weight:2, x:0, y:1, appearance:{icon:null,shape:'circle',color:null}, tags:['demo'], links:[]};
          const data = {type:'videron:data', apiVersion:1, language:'ru', areas:[], notes:[visible]};
          const reply = {type:'videron:response', requestId:'1', result:{id:'1',text:'Approved',type:'text'}};
          for (const ok of [data, reply, {type:'videron:init',html:'<p>test</p>',theme:'dark'},
                  {type:'videron:theme',theme:'light'}, {type:'videron:command',id:'cmd',noteId:null}]) send(ok);
          if (received.length !== 5 || refused.length !== 0) throw Error('valid projection lost');
          const deny = [{type:'credentials'}, {plain:'hidden'}, {password:'hidden'}, {sealed:null},
              {board:{}}, {body:[{type:'credentials'}]}, {tags:[{password:'hidden'}]},
              {appearance:{shape:'circle', folderPath:'hidden'}}, {title:{text:'hidden'}}];
          for (const bad of deny) {
            send({...data,notes:[visible,{...visible,...bad}]});
            send({...reply,result:{...reply.result,...bad}});
          }
          if (received.length !== 5 || refused.length !== 2*deny.length ||
              refused.some(e => e !== 'fixture:{"type":"videron:error"}')) throw Error('private data forwarded');
        "#;
        let output = std::process::Command::new("node")
            .env_remove("NODE_OPTIONS")
            .args(["--eval", &probe.replace("BRIDGE", bridge)])
            .output()
            .expect("local Node 18+");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn pipes_reject_truncation_overflow_and_nul() {
        assert_eq!(read(&mut &b"{}\n"[..], 2).as_deref(), Some("{}"));
        for bad in [b"{}".as_slice(), b"{...}\n", b"{\0}\n", b"[]\n"] {
            assert!(read(&mut bad.as_ref(), 3).is_none());
        }
        assert!(read(&mut &b"{}\n"[..], TO_VIEW).is_some());
    }
}
