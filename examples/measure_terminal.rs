//! Pure transcript benchmarks in measure-cycle. The explicit --python option
//! additionally launches a fixed interactive fixture in a desktop build.
use std::{hint::black_box, time::Instant};
use videron_map::terminal_log::{Kind, LIMIT, Log};

fn report(label: &str, mut ms: Vec<f64>) {
    ms.sort_by(f64::total_cmp);
    let n = ms.len();
    println!(
        "{label} ms p50 {:.5} p95 {:.5} max {:.5}",
        ms[n / 2],
        ms[(n * 95).div_ceil(100) - 1],
        ms[n - 1]
    );
}
fn main() {
    #[cfg(feature = "desktop")]
    if std::env::args().any(|a| a == "--python") {
        return interactive();
    }
    for (label, line) in [
        ("lines", "sample: 1234567\n"),
        ("blank", "\n"),
        ("unicode", "🔹"),
    ] {
        let batch = line.repeat(65536 / line.len());
        let mut times = Vec::new();
        let mut pages = Vec::new();
        for n in 0..22 {
            let mut log = Log::default();
            let start = Instant::now();
            for _ in 0..48 {
                log.push(Kind::Out, black_box(&batch));
            }
            let elapsed = start.elapsed().as_secs_f64() * 1000.;
            assert!(log.truncated() && (LIMIT - 65536..=LIMIT).contains(&log.bytes()));
            assert!(log.text().ends_with(line));
            let start = Instant::now();
            for _ in 0..1000 {
                for i in log.len() - 30..log.len() {
                    black_box(log.line(black_box(i)));
                }
            }
            if n > 0 {
                times.push(elapsed);
                pages.push(start.elapsed().as_secs_f64());
            }
        }
        report(&format!("3 MiB {label}"), times);
        report(&format!("30 visible rows {label}"), pages);
    }
}

#[cfg(feature = "desktop")]
fn interactive() {
    use videron_map::python_run::{self, Event};
    let mut launch = Vec::new();
    let mut answer = Vec::new();
    let mut exit = Vec::new();
    for _ in 0..11 {
        let start = Instant::now();
        let run = python_run::start("s=input('ready> ')\nprint('ok',s)".into()).unwrap();
        let events = run.events();
        let mut sent = None;
        let mut out = String::new();
        loop {
            let event = events.recv_blocking().unwrap();
            let now = Instant::now();
            match event {
                Event::Started => {}
                Event::Stdout(text) => {
                    out.push_str(&text);
                    if out == "ready> " {
                        launch.push((now - start).as_secs_f64() * 1000.);
                        run.input("тест".to_owned()).unwrap();
                        sent = Some(now);
                    } else if out.ends_with('\n') {
                        answer.push((now - sent.unwrap()).as_secs_f64() * 1000.);
                    }
                }
                Event::Exit(0) => {
                    exit.push((now - sent.unwrap()).as_secs_f64() * 1000.);
                    assert_eq!(out.replace("\r\n", "\n"), "ready> ok тест\n");
                    break;
                }
                other => panic!("Unexpected Python event: {other:?}"),
            }
        }
    }
    assert_eq!((launch.len(), answer.len(), exit.len()), (11, 11, 11));
    report("start to first prompt", launch);
    report("input to output", answer);
    report("input to exit", exit);
}
