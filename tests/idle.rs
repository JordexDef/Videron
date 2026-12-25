//! Deterministic time and isolated preferences only, never the running profile.
use std::{
    fs,
    time::{Duration, Instant, SystemTime},
};
use tempfile::tempdir;
use videron_map::idle::{
    IDLE_CHOICES, Idle, NOTE_CHOICES, NoteTerm, Preferences, RETRY_AFTER, Stamp,
};

fn clocks() -> impl Fn(u64, i64) -> Stamp {
    let origin = Instant::now();
    let wall = SystemTime::UNIX_EPOCH + Duration::from_secs(86_400);
    move |mono_ms, wall_ms| {
        let offset = Duration::from_millis(wall_ms.unsigned_abs());
        let current = if wall_ms < 0 {
            wall - offset
        } else {
            wall + offset
        };
        Stamp::from_clocks(origin + Duration::from_millis(mono_ms), current)
    }
}

#[test]
fn inactivity_uses_only_trusted_activity_and_blocks_the_first_late_event() {
    let at = clocks();
    let mut timer = Idle::new(1, at(0, 0));
    assert!(!timer.touch(at(50_000, 50_000)));
    assert_eq!(
        timer.remaining(at(60_000, 60_000)),
        Some(Duration::from_secs(50))
    );
    // A redraw or focus change observes, but never extends, the deadline.
    assert!(!timer.expired(at(109_999, 109_999)));
    assert_eq!(timer.remaining(at(110_000, 110_000)), Some(Duration::ZERO));
    assert!(timer.touch(at(110_000, 110_000)));
    assert!(timer.touch(at(110_001, 110_001)));
    timer.reset(1, at(111_000, 111_000));
    assert!(!timer.touch(at(112_000, 112_000)));
}

#[test]
fn elapsed_time_survives_suspend_and_clock_rollback() {
    let at = clocks();
    let start = at(0, 0);
    // The monotonic clock can stop during standby, and a wall clock can roll back.
    for now in [at(0, 301_000), at(300_000, -120_000)] {
        let mut idle = Idle::new(5, start);
        assert!(idle.touch(now));
        assert!(NoteTerm::Minutes(5).expired(start, now));
    }
    assert_eq!(
        at(4_000, -3_600_000).elapsed_since(start),
        Duration::from_secs(4)
    );
    assert_eq!(at(90, 100).elapsed_since(start), Duration::from_millis(100));
}

#[test]
fn typing_resets_global_timer_but_cannot_extend_a_note_unlock() {
    let at = clocks();
    let start = at(0, 0);
    let mut idle = Idle::new(1, start);
    for ms in (30_000..=300_000).step_by(30_000) {
        let now = at(ms, ms as i64);
        assert!(!idle.touch(now));
        assert_eq!(NoteTerm::Minutes(5).expired(start, now), ms >= 300_000);
    }
    let now = at(300_000, 300_000);
    assert_eq!(
        NoteTerm::Minutes(15).remaining(start, now),
        Some(Duration::from_secs(600))
    );
    assert_eq!(
        NoteTerm::Minutes(60).remaining(start, now),
        Some(Duration::from_secs(3300))
    );
    for policy in [NoteTerm::Workspace, NoteTerm::Close] {
        assert_eq!(policy.remaining(start, now), None);
        assert!(!policy.expired(start, now));
    }
    assert_eq!(RETRY_AFTER, Duration::from_secs(10));
}

#[test]
fn disabled_custom_and_large_timeouts_are_distinct() {
    let at = clocks();
    let start = at(0, 0);
    let mut idle = Idle::new(0, start);
    assert_eq!(idle.remaining(start), None);
    assert!(!idle.touch(at(3_600_000, 3_600_000)));
    idle.reset(13, start);
    assert_eq!(idle.remaining(start), Some(Duration::from_secs(780)));
    idle.reset(u32::MAX, start);
    let full = u64::from(u32::MAX) * 60;
    assert_eq!(idle.remaining(start), Some(Duration::from_secs(full)));
    assert_eq!(
        idle.remaining(at(500, 500)),
        Some(Duration::from_millis(full * 1000 - 500))
    );
    idle.reset(0, start);
    assert!(!idle.expired(at(0, 86_400_000)));
}

#[test]
fn only_policy_choices_are_persisted_and_custom_minutes_are_sorted() {
    let root = tempdir().unwrap();
    let dir = root.path().join("test-only");
    let empty = Preferences::load_in(&dir).unwrap();
    assert_eq!(
        empty,
        Preferences {
            idle_minutes: 0,
            note: NoteTerm::Close
        }
    );
    assert_eq!(empty.idle_choices(), IDLE_CHOICES);
    assert!(!dir.exists());
    for note in NOTE_CHOICES {
        let prefs = Preferences {
            idle_minutes: 13,
            note,
        };
        prefs.save_in(&dir).unwrap();
        let restored = Preferences::load_in(&dir).unwrap();
        assert_eq!(restored, prefs);
        assert_eq!(restored.idle_choices(), [0, 1, 5, 13, 15, 30, 60]);
    }
    let files = fs::read_dir(&dir)
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(files.len(), 1);
    let raw = fs::read_to_string(files[0].path()).unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&raw).unwrap(),
        serde_json::json!({"idle_minutes":13,"note":"workspace"})
    );
    let prefs = Preferences {
        idle_minutes: 60,
        note: NoteTerm::Minutes(60),
    };
    prefs.save_in(&dir).unwrap();
    assert_eq!(
        Preferences::load_in(&dir).unwrap().idle_choices(),
        IDLE_CHOICES
    );
    let bad = Preferences {
        idle_minutes: 15,
        note: NoteTerm::Minutes(0),
    };
    assert!(bad.save_in(&dir).is_err());
    assert_eq!(Preferences::load_in(&dir).unwrap(), prefs);
}

#[test]
fn damaged_or_unreadable_preferences_never_silently_disable_protection() {
    let dir = tempdir().unwrap();
    let file = dir.path().join("lock-preferences.json");
    for invalid in [
        r#"{"note":"close","idle_minutes":-1}"#,
        r#"{"note":"close","idle_minutes":0.5}"#,
        r#"{"note":"close","idle_minutes":"5"}"#,
        r#"{"note":"close","idle_minutes":5,"idle_minutes":0}"#,
        r#"{"note":"workspace","idle_minutes":1,"unknown":true}"#,
        r#"{"note":{"minutes":7},"idle_minutes":0}"#,
        r#"[0,"close"]"#,
        "{}",
        "",
    ] {
        fs::write(&file, invalid).unwrap();
        assert!(Preferences::load_in(dir.path()).is_err());
    }
    fs::write(&file, vec![b'a'; 4097]).unwrap();
    assert!(Preferences::load_in(dir.path()).is_err());
    assert!(Preferences::default().save_in(dir.path()).is_err());
    assert_eq!(fs::metadata(&file).unwrap().len(), 4097);
    fs::remove_file(&file).unwrap();
    fs::create_dir(&file).unwrap();
    assert!(Preferences::load_in(dir.path()).is_err());
    assert!(Preferences::default().save_in(dir.path()).is_err());
    assert!(file.is_dir());
}
