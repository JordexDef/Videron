use super::*;
use serde_json::{Value, json};

#[test]
fn paired_config_has_only_runtime_path_flag_and_device_credentials() {
    let temp = tempfile::tempdir().unwrap();
    let dir = &temp.path().join("mcp");
    assert!(list(dir).unwrap().is_empty());
    let client = register(dir, "  Тестовый агент  ").unwrap();
    assert_eq!(client.name, "Тестовый агент");
    assert_eq!(list(dir).unwrap(), [client.clone()]);
    let secret = key(dir, &client.id).unwrap();
    assert!(valid_token(&client.id, 24));
    assert!(valid_token(&secret, 43));
    assert!(!format!("{client:?}").contains(secret.as_str()));
    let output: Value = serde_json::from_str(&config(dir, &client.id).unwrap()).unwrap();
    assert!(
        output
            == json!({"mcpServers":{"videron":{
                "command":std::env::current_exe().unwrap(),
                "args":["--agent-mcp-paired"],
                "env":{"VIDERON_AGENT_CLIENT":client.id,"VIDERON_AGENT_KEY":secret.as_str()}
            }}})
    );
    #[cfg(windows)]
    {
        let data = fs::read(dir.join(FILE)).unwrap();
        assert!(!data.windows(secret.len()).any(|w| w == secret.as_bytes()));
        assert!(
            !data
                .windows(client.name.len())
                .any(|w| w == client.name.as_bytes())
        );
        assert!(serde_json::from_slice::<Value>(&data).is_err());
    }
    assert!(list(&temp.path().join("another")).unwrap().is_empty());
}

#[test]
fn names_and_client_limit_follow_the_go_client() {
    let temp = tempfile::tempdir().unwrap();
    let dir = &temp.path().join("mcp");
    for name in ["", "  ", "a\nb", "a\0b", &"🦀".repeat(65)] {
        assert_eq!(register(dir, name), Err(NAME));
    }
    let full_name = "🦀".repeat(64);
    assert_eq!(register(dir, &full_name).unwrap().name, full_name);
    register(dir, "Пример (A+)").unwrap();
    assert_eq!(register(dir, " ПРИМЕР (a+) "), Err(DUPLICATE));
    register(dir, "Пример A").unwrap();
    let mut registry = Registry::open(dir).unwrap();
    for i in registry.entries.len()..64 {
        registry.entries.push(Pair {
            id: token::<18>().unwrap(),
            name: i.to_string(),
            key: token::<32>().unwrap(),
        });
    }
    registry.save().unwrap();
    assert_eq!(register(dir, "Extra"), Err(FULL));
    assert_eq!(list(dir).unwrap().len(), 64);
}

#[test]
fn forgetting_is_persistent_and_stale_edits_cannot_restore_an_old_key() {
    let temp = tempfile::tempdir().unwrap();
    let dir = &temp.path().join("mcp");
    let a = register(dir, "A").unwrap();
    let b = register(dir, "B").unwrap();
    let old_key = key(dir, &a.id).unwrap();
    let prior = Registry::open(dir).unwrap();
    forget(dir, &a.id).unwrap();
    assert!(prior.save().is_err());
    assert_eq!(list(dir).unwrap(), [b.clone()]);
    assert!(matches!(key(dir, &a.id), Err(UNKNOWN)));
    assert!(matches!(config(dir, &a.id), Err(UNKNOWN)));
    assert_eq!(forget(dir, &a.id), Err(UNKNOWN));
    let again = register(dir, "A").unwrap();
    assert_ne!(again.id, a.id);
    assert!(key(dir, &again.id).unwrap() != old_key);
    assert!(config(dir, &b.id).is_ok());
}

#[test]
fn damaged_or_oversized_storage_is_never_silently_replaced() {
    let temp = tempfile::tempdir().unwrap();
    let dir = &temp.path().join("mcp");
    register(dir, "A").unwrap();
    for damaged in [vec![0; LIMIT + 1], b"bad".to_vec()] {
        fs::write(dir.join(FILE), &damaged).unwrap();
        assert_eq!(list(dir), Err(STORE));
        assert_eq!(register(dir, "B"), Err(STORE));
        assert!(fs::read(dir.join(FILE)).unwrap() == damaged);
    }
}

#[cfg(unix)]
#[test]
fn open_rejects_replaced_or_world_readable_registry() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
    let temp = tempfile::tempdir().unwrap();
    let dir = &temp.path().join("mcp");
    let file = dir.join(FILE);
    register(dir, "Sample").unwrap();
    assert_eq!(dir.metadata().unwrap().mode() & 0o777, 0o700);
    assert_eq!(file.metadata().unwrap().mode() & 0o777, 0o600);
    fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(list(dir), Err(STORE));
    fs::rename(&file, dir.join("old")).unwrap();
    symlink("old", &file).unwrap();
    assert_eq!(list(dir), Err(STORE));
    symlink(dir, temp.path().join("other")).unwrap();
    assert_eq!(list(&temp.path().join("other")), Err(STORE));
}
