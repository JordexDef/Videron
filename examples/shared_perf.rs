//! Storage calls for the 7.1/7.2 performance cycle. Only temporary files.
//! The offline transfer of immutable files is outside each timed interval.
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashSet},
    fs, io,
    path::Path,
    time::Instant,
};
use videron_map::{
    save_layout::Layout,
    storage::{OpenFile, SharedUpdate, Store},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const SAMPLES: usize = 3;

#[derive(Default)]
struct Timings(BTreeMap<&'static str, Vec<f64>>);

impl Timings {
    fn time<T>(&mut self, label: &'static str, f: impl FnOnce() -> T) -> T {
        let start = Instant::now();
        let result = f();
        let ms = start.elapsed().as_secs_f64() * 1000.;
        self.0.entry(label).or_default().push(ms);
        result
    }

    fn report(self, count: usize) {
        println!("shared {count} notes");
        for (name, mut ms) in self.0 {
            ms.sort_by(f64::total_cmp);
            let n = ms.len();
            if n == 1000 {
                println!(
                    "{name} ms p50 {:.5} p95 {:.5} max {:.5} (n={n})",
                    ms[n / 2],
                    ms[949],
                    ms[n - 1]
                );
            } else {
                assert_eq!(n, SAMPLES);
                println!(
                    "{name} median_ms={:.5} max_ms={:.5} (n={n})",
                    ms[n / 2],
                    ms[n - 1]
                );
            }
        }
    }
}

fn space(count: usize) -> Value {
    let notes: Vec<_> = (0..count)
        .map(|i| {
            let text = format!("{i:04} {}", "x".repeat(1019));
            json!({
                "id":format!("n{i}"), "type":"text", "title":format!("Note {i}"),
                "bodyVersion":1, "body":[{"type":"paragraph","runs":[{"text":text}]}],
                "plain":text, "weight":text.len(), "tags":[], "links":[],
                "x":(i%32)*100, "y":(i/32)*100
            })
        })
        .collect();
    json!({"name":"Fixture","areas":[],"notes":notes})
}

fn passwords(t: &mut Timings, count: usize) -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("library.json");
    let doc = json!({"version":3,"active":"main","spaces":{"main":space(count)}});
    fs::write(&path, serde_json::to_vec(&doc)?)?;
    let mut file = Store::open(&path, None)?;
    // The setup cost and previous projection's destruction are outside time().
    for i in 0..=SAMPLES {
        let mut warmup = Timings::default();
        let times = if i == 0 { &mut warmup } else { &mut *t };
        let first = format!("fixture-first-{i}");
        let next = format!("fixture-next-{i}");
        let layout = Layout::capture(&file.file.maps);
        file = times.time("library set", || {
            file.store
                .change_library_password(None, Some(&first), &layout)
        })?;
        assert!(file.store.encrypted());
        file = times.time("library password open", || Store::open(&path, Some(&first)))?;
        let title = format!("изменение {i}");
        file.store.rename("n1", None, &title)?;
        times.time("library encrypted save", || file.store.save(&layout))?;
        let handle = file.store.access().ok_or("missing session handle")?;
        file = times.time("library session open", || handle.reopen(&path))?;
        assert_eq!(file.store.editor_note("n1").unwrap()["title"], title);
        file = times.time("library rotate", || {
            file.store
                .change_library_password(Some(&first), Some(&next), &layout)
        })?;
        assert!(file.store.encrypted());
        file = times.time("library remove", || {
            file.store
                .change_library_password(Some(&next), None, &layout)
        })?;
        assert!(!file.store.encrypted());
        file = times.time("note set", || {
            file.store.protect_note("n0", &first, &layout)
        })?;
        file = times.time("note rotate", || {
            file.store
                .change_note_password("n0", &first, Some(&next), &layout)
        })?;
        assert!(file.store.editor_note("n0").is_none());
        file = times.time("note remove", || {
            file.store.change_note_password("n0", &next, None, &layout)
        })?;
        assert_eq!(
            file.store.editor_note("n0").unwrap()["plain"],
            doc["spaces"]["main"]["notes"][0]["plain"]
        );
    }
    let reopened = Store::open(&path, None)?;
    assert_eq!(reopened.file.maps[0].scene.nodes.len(), count);
    assert_eq!(reopened.store.editor_note("n0").unwrap()["title"], "Note 0");
    Ok(())
}

// The clients exchange history records only. Never copy a working file over
// the peer's offline edits or overwrite any immutable record.
fn deliver(src: &Path, dst: &Path) -> io::Result<()> {
    fs::create_dir_all(dst)?;
    let names = fs::read_dir(dst)?
        .map(|e| e.map(|f| f.file_name()))
        .collect::<io::Result<HashSet<_>>>()?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let name = entry.file_name();
        let kind = entry.file_type()?;
        if kind.is_dir() {
            deliver(&entry.path(), &dst.join(name))?;
        } else if kind.is_file() && !names.contains(&name) {
            fs::copy(entry.path(), dst.join(name))?;
        }
    }
    Ok(())
}

fn edit(file: &mut OpenFile, id: &str, text: &str) -> Result<()> {
    let body = [json!({"type":"paragraph","runs":[{"text":text}]})];
    file.store.edit_note(id, text, &body)?;
    file.store.save(&Layout::capture(&file.file.maps))?;
    Ok(())
}

fn apply(t: &mut Timings, label: &'static str, file: &OpenFile) -> Result<OpenFile> {
    let layout = Layout::capture(&file.file.maps);
    match t.time(label, || file.store.sync_folder(&layout, None))? {
        SharedUpdate::Applied(fresh) => Ok(*fresh),
        _ => Err("expected two disjoint edits to converge".into()),
    }
}

fn shared(t: &mut Timings, count: usize) -> Result<()> {
    let left = tempfile::tempdir()?;
    let right = tempfile::tempdir()?;
    let file_a = left.path().join("Videron.space");
    let file_b = right.path().join("Videron.space");
    let history_a = left.path().join(".videron-sync");
    let history_b = right.path().join(".videron-sync");
    let mut data = space(count);
    data["_videronSync"] = json!({"lineage":"a".repeat(64)});
    fs::write(&file_a, serde_json::to_vec(&data)?)?;
    let mut a = Store::open(&file_a, None)?;
    a.store.save(&Layout::capture(&a.file.maps))?;
    fs::copy(&file_a, &file_b)?;
    deliver(&history_a, &history_b)?;
    let mut b = Store::open(&file_b, None)?;

    for i in 0..=SAMPLES {
        let mut warmup = Timings::default();
        let times = if i == 0 { &mut warmup } else { &mut *t };
        let one = format!("A-{i}");
        let two = format!("B-{i}");
        edit(&mut a, "n0", &one)?;
        edit(&mut b, "n1", &two)?;
        deliver(&history_b, &history_a)?;
        a = apply(times, "merge A", &a)?;
        deliver(&history_a, &history_b)?;
        b = apply(times, "fast forward B", &b)?;
        let layout = Layout::capture(&b.file.maps);
        let before = b.store.folder_stamp()?.ok_or("missing history stamp")?;
        assert!(matches!(
            times.time("no change B", || b.store.sync_folder(&layout, None))?,
            SharedUpdate::Current
        ));
        assert_eq!(Some(before), b.store.folder_stamp()?);
        let mut merged_head = None;
        for path in [&file_a, &file_b] {
            let opened = Store::open(path, None)?;
            assert_eq!(opened.file.maps[0].scene.nodes.len(), count);
            assert_eq!(opened.store.editor_note("n0").unwrap()["plain"], one);
            assert_eq!(opened.store.editor_note("n1").unwrap()["plain"], two);
            assert_eq!(
                opened.store.editor_note("n2").unwrap()["plain"],
                data["notes"][2]["plain"]
            );
            let disk: Value = serde_json::from_slice(&fs::read(path)?)?;
            let head = disk["_videronSync"]["head"]
                .as_str()
                .ok_or("missing merged head")?;
            assert_eq!(
                head,
                merged_head.get_or_insert_with(|| head.to_owned()).as_str()
            );
        }
    }
    let stamp = a.store.folder_stamp()?.ok_or("missing history stamp")?;
    for _ in 0..1000 {
        assert_eq!(
            t.time("idle stamp", || a.store.folder_stamp())?.as_ref(),
            Some(&stamp)
        );
    }
    Ok(())
}

// Exercise the real transition and receipt verification without including
// fixture creation, transfer, or the user's time choosing a password.
fn protect(t: &mut Timings, count: usize) -> Result<()> {
    let mut data = space(count);
    data["_videronSync"] = json!({"lineage":"a".repeat(64)});
    let original = serde_json::to_vec(&data)?;
    for i in 0..=SAMPLES {
        let home = tempfile::tempdir()?;
        let root = tempfile::tempdir()?;
        let main = root.path().join("Videron.space");
        fs::write(&main, &original)?;
        let mut file = Store::open(&main, None)?;
        file.store.save(&Layout::capture(&file.file.maps))?;
        for version in 1..=4 {
            edit(&mut file, "n0", &format!("note revision {version}"))?;
        }
        let mut warmup = Timings::default();
        let times = if i == 0 { &mut warmup } else { &mut *t };
        let password = "temporary fixture password";
        let start = Instant::now();
        let staged = times.time("protection prepare", || {
            file.store.prepare_protection(password)
        })?;
        let (encrypted, pending) =
            times.time("protection switch", || staged.commit(home.path()))?;
        times
            .0
            .entry("protection total")
            .or_default()
            .push(start.elapsed().as_secs_f64() * 1000.);
        assert!(!pending && encrypted.store.encrypted());
        assert!(Store::open(&main, None).is_err());
        let next = times.time("protected reopen", || Store::open(&main, Some(password)))?;
        assert_eq!(next.store.current_space().notes, count);
        assert_eq!(
            next.store.editor_note("n0").unwrap()["plain"],
            "note revision 4"
        );
        assert_eq!(
            next.store.editor_note("n1").unwrap()["plain"],
            data["notes"][1]["plain"]
        );
    }
    Ok(())
}

fn main() -> Result<()> {
    let protection = std::env::args().any(|arg| arg == "--protection");
    for count in [10, 1000] {
        let mut times = Timings::default();
        if protection {
            protect(&mut times, count)?;
        } else {
            passwords(&mut times, count)?;
            shared(&mut times, count)?;
        }
        times.report(count);
    }
    Ok(())
}
