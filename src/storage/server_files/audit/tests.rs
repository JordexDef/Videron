use super::*;
use crate::{board::Command, folders::FolderMap, geometry::p, save_layout::Layout};
use tempfile::tempdir;

fn measured(store: &Store) -> Audit {
    let source = store.server_files().unwrap();
    // The bootstrap may predate any note.
    let mut audit = Audit {
        lineage: source.lineage().into(),
        main: Some(AuditFile {
            id: MAIN.into(),
            bytes: Some(111),
        }),
        revisions: vec![],
        objects: vec![],
        disk_files: None,
        disk_bytes: None,
        container_count: None,
        revision_bytes: Some(0),
        object_bytes: Some(0),
        bytes: Some(111),
    };
    for path in source.list().unwrap() {
        let rec = record(&audit.lineage, &path).unwrap();
        let size = source.read(&path).unwrap().len() as u64;
        let row = AuditFile {
            id: rec.id.into(),
            bytes: Some(size),
        };
        let bucket = if rec.kind == "objects" {
            audit.objects.push(row);
            &mut audit.object_bytes
        } else {
            audit.revisions.push(row);
            &mut audit.revision_bytes
        };
        *bucket.as_mut().unwrap() += size;
        *audit.bytes.as_mut().unwrap() += size;
    }
    audit
}

#[test]
fn attributes_shared_fragments_and_old_objects_only_once() {
    for password in [None, Some("audit-example")] {
        let dir = tempdir().unwrap();
        let path = dir.path().join(MAIN);
        let empty = Store::create_workspace(&path, "Workspace", password).unwrap();
        let large = "chunk data ".repeat(4400);
        let first = empty.store.create_note("A", &large, None, 1., 1.).unwrap();
        let mut f = first.store.create_note("B", &large, None, 2., 2.).unwrap();
        let note = f.file.maps[0].scene.nodes[0].id.clone();
        let folder = f.store.new_folder_id(1).unwrap();
        let maps = &mut f.file.maps;
        maps.push(FolderMap {
            id: folder,
            title: "Test".into(),
            ..Default::default()
        });
        f.file
            .board
            .run(maps, 0, Command::Folder(1, p(500., 0.)))
            .unwrap();
        f.store.rename(&note, None, "Renamed").unwrap();
        f.store.save(&Layout::capture(maps)).unwrap();
        let audit = measured(&f.store);
        let usage = f.store.audit_breakdown(&audit, &|| false).unwrap();
        assert_eq!(usage.notes, 2);
        assert_eq!(usage.note_data.files, 2);
        assert_eq!(usage.fragments.files, 1);
        assert!(usage.fragments.bytes >= large.len() as u64);
        assert!(usage.map.files > 0);
        assert_eq!(usage.previous + 1, audit.revisions.len());
        assert!(usage.history.files > usage.previous);
        assert!(usage.other.files >= 2 && usage.other.bytes >= 111);
        let groups = [
            usage.note_data,
            usage.map,
            usage.fragments,
            usage.history,
            usage.other,
        ];
        assert_eq!(
            groups.iter().map(|g| g.bytes).sum::<u64>(),
            audit.bytes.unwrap()
        );
        assert_eq!(groups.iter().map(|g| g.files).sum::<usize>(), audit.count());
        assert_eq!(audit, measured(&f.store));
    }
}

#[test]
fn stale_incomplete_legacy_and_tampered_inventories_do_not_report_estimates() {
    let dir = tempdir().unwrap();
    let path = dir.path().join(MAIN);
    let empty = Store::create_workspace(&path, "Workspace", None).unwrap();
    let f = empty
        .store
        .create_note("A", "content", None, 1., 1.)
        .unwrap();
    let audit = measured(&f.store);
    let inspect = |report: &Audit| f.store.audit_breakdown(report, &|| false);
    assert!(inspect(&audit).is_ok());
    assert!(f.store.audit_breakdown(&audit, &|| true).is_err());
    let mut stale = audit.clone();
    stale.lineage = "z".repeat(64);
    assert!(inspect(&stale).is_err());
    let mut stale = audit.clone();
    stale.bytes = None;
    assert!(inspect(&stale).is_err());
    let mut stale = audit.clone();
    stale.objects.pop();
    assert!(inspect(&stale).is_err());
    let mut stale = audit.clone();
    stale.revisions[0].bytes = Some(2);
    assert!(inspect(&stale).is_err());

    let object = dir
        .path()
        .join(ROOT)
        .join(&audit.lineage)
        .join("objects")
        .join(format!("{}.json", audit.objects[0].id));
    let bytes = audit.objects[0].bytes.unwrap();
    std::fs::write(object, vec![0; bytes as usize]).unwrap();
    assert!(inspect(&audit).is_err());
}

#[test]
fn a_trimmed_graph_counts_only_live_revisions_and_reachable_history() {
    let dir = tempdir().unwrap();
    let path = dir.path().join(MAIN);
    let empty = Store::create_workspace(&path, "Workspace", None).unwrap();
    let mut file = empty.store.create_note("A", "body", None, 1., 1.).unwrap();
    let note = file.file.maps[0].scene.nodes[0].id.clone();
    for title in ["Second", "Third", "Fourth"] {
        file.store.rename(&note, None, title).unwrap();
        file.store.save(&Layout::capture(&file.file.maps)).unwrap();
    }
    let store = &file.store;
    let files = store.server_files().unwrap();
    let before = measured(store);
    let ids = before.revisions.iter().map(|r| r.id.as_str()).collect();
    let mut ledger = Ledger::default();
    files.inspect_history(&mut ledger, &ids, &|| false).unwrap();
    let cut = ledger
        .plan(&ids, None, store.server_head().unwrap(), 2)
        .unwrap()
        .unwrap();
    let window = Window {
        lineage: before.lineage.clone(),
        version: "f".repeat(64),
        retired: cut.retire,
    };
    window.save(&path).unwrap();
    for id in window.retired.keys() {
        files.erase_record("revisions", id).unwrap();
    }
    for id in cut.objects {
        files.erase_record("objects", &id).unwrap();
    }
    assert!(store.audit_breakdown(&before, &|| false).is_err());
    let after = measured(store);
    let usage = store.audit_breakdown(&after, &|| false).unwrap();
    assert_eq!(usage.notes, 1);
    assert_eq!(usage.previous, 1);
    assert_eq!(usage.history.files, 2); // old revision and its replaced note
    assert_eq!(usage.note_data.files, 1);
    assert!(after.bytes < before.bytes);
}
