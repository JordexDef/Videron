//! cargo run --release --no-default-features --example measure_delimited
//! Pure engine timings. Fixture generation, hashing and validation are untimed.
use sha2::{Digest, Sha256};
use std::fmt::Write;
use std::sync::atomic::AtomicBool;
use std::time::Instant;
use videron_map::delimited::{Index, Operation};

const N: usize = 1_000_000;
const RUNS: usize = 3;
const STEP: u64 = 524_287;
const INVERSE: u64 = 732_223;

// Captured independently using createDelimitedIndex and cellEdit from the
// Go client's frontend/delimited-engine.js. Order: source, edit, sort, unique.
const GO_CSV: [&str; 4] = [
    "c21e4ca37adcebbb4ba518af853377a046be9c126b8d0803b4ff327ccf3122ff",
    "7fa923ec271f19e4ff709e69a0aa3930f9619a6a4469c72935b7cd6dc7fabeb5",
    "c50593c5f4d15b2267725f5b9a015f62a0f842452488a651fa47bc37ea605115",
    "b2e71028ee9509931412dce359d6ab16f70a2d35e072991adfca08aa49fda9a7",
];
const GO_TSV: [&str; 4] = [
    "ddf2465694e4a0617cc28dbc4c5b608fd1b5913cc90022dbbe896380a7280dfa",
    "413c92ad640324709c769d46e0d247b8b80ee1b731d4322155beb9d42dc6a50f",
    "2968148fd6241497d78e927dcd8e8c09db325d182845a7ada6765d447216c05f",
    "0eb30a1cd5feac02c76750ccc8e960609d4b3e951c3eedc215348d44fb4ce731",
];

#[derive(Clone, Copy)]
enum Fixture {
    Original,
    Sorted,
    Unique,
}

fn fixture(sep: char, kind: Fixture) -> String {
    // STEP permutes both [0,N) and [0,N/2). Each pair of group columns
    // occurs exactly twice, with distinct quoting on the second occurrence.
    let count = if matches!(kind, Fixture::Unique) {
        N / 2
    } else {
        N
    };
    let mut out = String::with_capacity(count * 30);
    write!(out, "\u{feff}row{sep}id{sep}group{sep}code{sep}text\r\n").unwrap();
    for pos in 0..count {
        let (row, id) = match kind {
            Fixture::Sorted => ((pos as u64 * INVERSE % N as u64) as usize, pos),
            _ => (pos, (pos as u64 * STEP % N as u64) as usize),
        };
        let q = if row >= N / 2 { "\"" } else { "" };
        write!(
            out,
            "{row}{sep}{id}{sep}{q}x{}{q}{sep}{}{sep}",
            id % 500,
            id / 500 % 1000
        )
        .unwrap();
        if row.is_multiple_of(32) {
            write!(out, "\"a{sep}\"\"b\"\"\r\nc\"").unwrap();
        } else {
            out.push_str("ok");
        }
        if pos + 1 < count {
            out.push_str(["\n", "\r\n", "\r"][pos % 3]);
        }
    }
    out
}

fn measure<I, T>(
    name: &str,
    mut prepare: impl FnMut() -> I,
    mut run: impl FnMut(I) -> T,
    mut verify: impl FnMut(T),
) {
    let mut times = Vec::new();
    for i in 0..=RUNS {
        let input = prepare();
        let start = Instant::now();
        let value = run(input);
        let ms = start.elapsed().as_secs_f64() * 1000.;
        verify(value);
        if i != 0 {
            times.push(ms);
        }
    }
    times.sort_by(f64::total_cmp);
    println!(
        "  {name:<24} median_ms={:.3} max_ms={:.3}",
        times[RUNS / 2],
        times[RUNS - 1]
    );
}

fn hex(digest: &[u8]) -> String {
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn main() {
    let cancel = AtomicBool::new(false);
    for (name, sep, expected) in [("CSV", b',', GO_CSV), ("TSV", b'\t', GO_TSV)] {
        let source = fixture(sep as char, Fixture::Original);
        let digest = Sha256::digest(source.as_bytes());
        println!(
            "{name} records={N} bytes={} runs={RUNS} sha256={}",
            source.len(),
            hex(&digest)
        );
        // Move each fresh source into the parser without timing a 26 MiB clone.
        let index = Index::parse(source, sep, &cancel).unwrap();
        measure(
            "parse",
            || index.source().to_owned(),
            |text| Index::parse(text, sep, &cancel).unwrap(),
            |parsed| {
                assert_eq!((parsed.rows(), parsed.cols()), (N + 1, 5));
                assert_eq!(parsed.cell(1, 4), format!("a{}\"b\"\r\nc", sep as char));
                assert_eq!(Sha256::digest(parsed.source().as_bytes()), digest);
            },
        );

        let value = format!("новая{}\"ячейка\"\n2", sep as char);
        let edited = index.source().replacen(
            &format!("\"a{}\"\"b\"\"\r\nc\"", sep as char),
            &format!("\"новая{}\"\"ячейка\"\"\r\n2\"", sep as char),
            1,
        );
        let edited_digest = Sha256::digest(edited.as_bytes());
        drop(edited);
        measure(
            "edit first (unshared)",
            || Index::parse(index.source().to_owned(), sep, &cancel).unwrap(),
            |mut view| {
                view.edit(1, 4, &value).unwrap().unwrap();
                view
            },
            |view| assert_eq!(Sha256::digest(view.source().as_bytes()), edited_digest),
        );
        measure(
            "edit first (snapshot)",
            || index.clone(),
            |mut view| {
                let delta = view.edit(1, 4, &value).unwrap().unwrap();
                (view, delta)
            },
            |(view, delta)| {
                assert_eq!(Sha256::digest(view.source().as_bytes()), edited_digest);
                let mut restored = view.source().to_owned();
                let start = delta.range.start;
                restored.replace_range(
                    start..start + delta.text.len(),
                    &index.source()[delta.range],
                );
                assert_eq!(Sha256::digest(restored.as_bytes()), digest);
            },
        );
        let sorted = fixture(sep as char, Fixture::Sorted);
        let sorted_digest = Sha256::digest(sorted.as_bytes());
        let unique_digest = Sha256::digest(fixture(sep as char, Fixture::Unique).as_bytes());
        assert_eq!(
            [
                hex(&digest),
                hex(&edited_digest),
                hex(&sorted_digest),
                hex(&unique_digest)
            ],
            expected
        );
        let sort = |column| Operation::Sort {
            column,
            descending: false,
        };
        measure(
            "sort by ID",
            || sort(1),
            |op| index.transform(true, op, &cancel).unwrap().unwrap(),
            |out| assert_eq!(Sha256::digest(out.as_bytes()), sorted_digest),
        );
        let ordered = Index::parse(sorted, sep, &cancel).unwrap();
        assert!(ordered.transform(true, sort(1), &cancel).unwrap().is_none());
        let restored = ordered.transform(true, sort(0), &cancel).unwrap().unwrap();
        assert_eq!(Sha256::digest(restored.as_bytes()), digest);
        drop(restored);
        drop(ordered);
        measure(
            "unique by pair",
            || Operation::Unique(vec![3, 2]),
            |op| index.transform(true, op, &cancel).unwrap().unwrap(),
            |out| assert_eq!(Sha256::digest(out.as_bytes()), unique_digest),
        );
        assert_eq!(Sha256::digest(index.source().as_bytes()), digest);
        println!(
            "  sorted={} unique={} edited={}",
            hex(&sorted_digest),
            hex(&unique_digest),
            hex(&edited_digest)
        );
    }
}
