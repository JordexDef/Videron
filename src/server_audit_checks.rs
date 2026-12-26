// Runs only against a fresh loopback server and a disposable desktop profile.
async fn verify_server_audit(h: WindowRef, cx: &mut AsyncApp) {
    use crate::server_ui::audit::{Action as Op, Group};
    let send = |cx: &mut AsyncApp, op| catalog(h, cx, Catalog::Audit(op));
    menu(h, cx);
    catalog(h, cx, Catalog::Settings(crate::settings::Section::Sync));
    send(cx, Op::Open);
    let entry = h
        .read_with(cx, |v, _| {
            let state = &v.library.server;
            assert!(!state.audit.as_ref().unwrap().entered);
            state
                .projects()
                .iter()
                .find(|e| e.id.is_empty())
                .unwrap()
                .clone()
        })
        .unwrap();
    // A stale event from an earlier panel cannot skip the introduction.
    send(cx, Op::Select(entry.clone()));
    send(cx, Op::AskDelete(entry.clone()));
    h.read_with(cx, |v, _| {
        let state = &v.library.server;
        assert!(state.audit.as_ref().unwrap().details.is_none());
        assert!(!state.form.active());
    })
    .unwrap();
    capture(h, cx, "server-audit-intro").await;
    send(cx, Op::Enter);
    capture(h, cx, "server-audit-projects").await;
    send(cx, Op::Select(entry.clone()));
    let loaded = |v: &MapView| {
        let state = &v.library.server;
        let details = state.audit.as_ref().unwrap().details.as_ref().unwrap();
        let Some(result) = &details.result else {
            return false;
        };
        let files = result.as_ref().unwrap();
        assert!(files.main.is_some() && !files.revisions.is_empty() && !files.objects.is_empty());
        assert_eq!(
            files.count(),
            files.revisions.len() + files.objects.len() + 1
        );
        assert!(files.bytes.is_some_and(|n| n > 0));
        let (_, usage) = details
            .breakdown
            .expect("matching verified server inventory");
        assert_eq!(usage.notes, 1);
        assert_eq!(usage.previous + 1, files.revisions.len());
        assert_eq!(usage.note_data.files, 1);
        assert!(v.audit_backup_available(&details.project));
        true
    };
    wait_for(h, cx, "server audit", loaded).await;
    let expanded = |cx: &mut AsyncApp| {
        h.read_with(cx, |v, _| {
            v.library
                .server
                .audit
                .as_ref()
                .unwrap()
                .details
                .as_ref()
                .unwrap()
                .expanded
        })
        .unwrap()
    };
    assert!(!expanded(cx));
    capture(h, cx, "server-audit-summary").await;
    send(cx, Op::ToggleDetails);
    assert!(expanded(cx));
    send(cx, Op::Toggle(Group::Objects));
    send(cx, Op::Inspect(Group::Objects, 0));
    h.read_with(cx, |v, _| {
        let details = v
            .library
            .server
            .audit
            .as_ref()
            .unwrap()
            .details
            .as_ref()
            .unwrap();
        assert_eq!(details.file().unwrap().id.len(), 64);
    })
    .unwrap();
    capture(h, cx, "server-audit-files").await;
    send(cx, Op::Refresh);
    wait_for(h, cx, "refreshed inventory", loaded).await;
    assert!(expanded(cx));
    send(cx, Op::Toggle(Group::Revisions));
    capture(h, cx, "server-audit-history").await;
    send(cx, Op::ToggleDetails);
    assert!(!expanded(cx));
    send(cx, Op::Backups(entry.clone()));
    wait_for(h, cx, "backup catalog from server audit", |v| {
        let p = v.library.server.backups.as_ref().unwrap();
        assert_eq!(p.error, None);
        p.list.is_some()
    })
    .await;
    catalog(h, cx, Catalog::Backup(crate::backup_ui::Action::Back));
    send(cx, Op::AskDelete(entry.clone()));
    press(h, cx, "enter");
    h.read_with(cx, |v, _| {
        let state = &v.library.server;
        assert!(
            matches!(&state.form.panel,Some(crate::server_projects::Panel::Delete(p)) if p==&entry)
        );
        assert!(state.form.job.is_none());
    })
    .unwrap();
    press(h, cx, "escape");
    h.read_with(cx, |v, _| {
        assert!(!v.library.server.form.active());
        assert!(loaded(v));
    })
    .unwrap();
    send(cx, Op::Back);
    send(cx, Op::Back);
    h.read_with(cx, |v, _| {
        assert!(v.library.server.audit.is_none());
        assert!(matches!(v.library.page, crate::library_ui::Page::Security));
        assert!(v.library.server.projects().contains(&entry));
    })
    .unwrap();
}
