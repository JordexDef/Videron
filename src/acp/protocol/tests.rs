use super::*;

const TEST_KEY: &str = "test-credential-with-varying-parts";
fn filter() -> Redactor {
    Redactor::new(Zeroizing::new(TEST_KEY.to_owned()))
}

#[test]
fn split_secrets_never_appear_in_snapshots_or_truncated_end() {
    for cut in 1..TEST_KEY.len() {
        let mut r = filter();
        assert_eq!(
            r.chunk(&format!("Visible 🌐 {}", &TEST_KEY[..cut])),
            "Visible 🌐 "
        );
        assert_eq!(
            r.chunk(&format!("{} / {}", &TEST_KEY[cut..], TEST_KEY)),
            "[redacted] / [redacted]"
        );
        assert_eq!(r.end(), "");
    }
    let mut r = filter();
    assert_eq!(r.chunk(&TEST_KEY[..18]), "");
    assert_eq!(r.end(), "[redacted]");
    let mut r = filter();
    assert_eq!(r.chunk("test"), "");
    // The final 't' can start another key. It is emitted at EOF or held
    // for the next chunk if the stream continues.
    let prefix = r.chunk(" document");
    assert_eq!(prefix, "test documen");
    assert_eq!(format!("{prefix}{}", r.end()), "test document");
    assert_eq!(r.chunk(&TEST_KEY[1..]), "[redacted]");
}

#[test]
fn rejects_duplicate_hidden_and_permanent_permission_options() {
    let r = filter();
    let grant = json!({"optionId":"approve","name":"Allow once","kind":"allow_once"});
    let deny = json!({"optionId":"reject","name":TEST_KEY,"kind":"reject_once"});
    let permanent = json!({"optionId":"always","name":"Allow forever","kind":"allow_always"});
    let ambiguous = json!({"optionId":"approve","name":"Reject","kind":"reject_once"});
    let permission =
        json!({"toolCall":{"title":format!("Open {TEST_KEY}")},"options":[grant,permanent,deny]});
    let safe = r.permission(&permission).unwrap();
    assert_eq!(safe.title, "Open [redacted]");
    assert_ne!(safe.id, r.permission(&permission).unwrap().id);
    assert_eq!(safe.options.len(), 2);
    assert_eq!(safe.options[1].name, "[redacted]");
    assert_eq!(safe.options[0].kind, "allow_once");
    for invalid in [
        json!([grant, ambiguous]),
        json!([permanent]),
        json!([]),
        json!([{"optionId":TEST_KEY,"kind":"allow_once"}]),
        json!([{"optionId":"","kind":"reject_once"}]),
        json!([{"optionId":"bad\nid","kind":"allow_once"}]),
        json!(
            (0..17)
                .map(|i| json!({"optionId":i.to_string(),"kind":"allow_once"}))
                .collect::<Vec<_>>()
        ),
    ] {
        assert!(r.permission(&json!({"options":invalid})).is_none());
    }
}

#[test]
fn bounds_utf8_transcript_and_rejects_oversized_stdout_before_newline() {
    for room in 0..10 {
        let mut text = "x".repeat(TRANSCRIPT - room);
        append(&mut text, "📝 こんにちは");
        assert!(text.len() <= TRANSCRIPT);
    }
    let mut input = b"{}\n\n".as_slice();
    assert!(matches!(read_line(&mut input),Event::Frame(v) if v.as_slice()==b"{}\n"));
    assert!(matches!(read_line(&mut input),Event::Frame(v) if v.as_slice()==b"\n"));
    assert!(matches!(read_line(&mut input), Event::Error(EXITED)));
    let mut oversized = BufReader::new(std::io::repeat(b'x'));
    assert!(matches!(read_line(&mut oversized), Event::Error(PROTOCOL)));
}
