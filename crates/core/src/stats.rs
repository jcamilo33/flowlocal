//! Usage numbers shown on the Dictation screen.

use chrono::{Duration, NaiveDate};
use serde::Serialize;
use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Stats {
    pub total_words: u64,
    pub total_words_label: String,
    pub wpm: u32,
    pub day_streak: u32,
    /// Typical wait after releasing the key, such as `0.9s`; `–` before any was measured.
    pub wait_label: String,
}

pub fn compute(
    total_words: u64,
    timed_words: u64,
    timed_duration_ms: u64,
    days: &BTreeSet<NaiveDate>,
    today: NaiveDate,
    median_wait_ms: Option<i64>,
) -> Stats {
    Stats {
        total_words,
        total_words_label: words_label(total_words),
        wpm: wpm(timed_words, timed_duration_ms),
        day_streak: day_streak(days, today),
        wait_label: wait_label(median_wait_ms),
    }
}

/// `0.9s`, `12s`, or `–` when nothing was measured.
pub fn wait_label(ms: Option<i64>) -> String {
    match ms {
        None => "–".into(),
        Some(ms) if ms < 9_950 => format!("{:.1}s", ms as f64 / 1_000.0),
        Some(ms) => format!("{}s", (ms as f64 / 1_000.0).round() as i64),
    }
}

/// `999`, `1.0K`, `32.0K`, `1.2M`.
pub fn words_label(words: u64) -> String {
    if words < 1_000 {
        words.to_string()
    } else if words < 999_950 {
        format!("{:.1}K", words as f64 / 1_000.0)
    } else {
        format!("{:.1}M", words as f64 / 1_000_000.0)
    }
}

/// Words per minute over the dictations that have a duration.
pub fn wpm(words: u64, duration_ms: u64) -> u32 {
    if duration_ms == 0 {
        return 0;
    }
    (words as f64 * 60_000.0 / duration_ms as f64).round() as u32
}

/// Consecutive local days with a dictation, ending today or, when today has
/// none yet, yesterday.
pub fn day_streak(days: &BTreeSet<NaiveDate>, today: NaiveDate) -> u32 {
    let mut day = if days.contains(&today) { today } else { today - Duration::days(1) };
    let mut streak = 0;
    while days.contains(&day) {
        streak += 1;
        day -= Duration::days(1);
    }
    streak
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn labels_and_streak() {
        assert_eq!(words_label(31_991), "32.0K");
        assert_eq!(words_label(999), "999");
        assert_eq!(words_label(1_000), "1.0K");
        assert_eq!(words_label(0), "0");
        assert_eq!(words_label(1_234_567), "1.2M");

        assert_eq!(wpm(31_991, 14_628_000), 131);
        assert_eq!(wpm(10, 0), 0);

        assert_eq!(wait_label(None), "–");
        assert_eq!(wait_label(Some(940)), "0.9s");
        assert_eq!(wait_label(Some(4_792)), "4.8s");
        assert_eq!(wait_label(Some(12_400)), "12s");

        let today = d(2026, 11, 11);
        let three: BTreeSet<_> = [d(2026, 11, 11), d(2026, 11, 10), d(2026, 11, 9)].into();
        assert_eq!(day_streak(&three, today), 3);

        // nothing today yet: the streak still counts up to yesterday
        let until_yesterday: BTreeSet<_> = [d(2026, 11, 10), d(2026, 11, 9)].into();
        assert_eq!(day_streak(&until_yesterday, today), 2);

        let stale: BTreeSet<_> = [d(2026, 11, 9), d(2026, 11, 8)].into();
        assert_eq!(day_streak(&stale, today), 0);

        // a gap ends the streak
        let gap: BTreeSet<_> = [d(2026, 11, 11), d(2026, 11, 10), d(2026, 11, 8)].into();
        assert_eq!(day_streak(&gap, today), 2);

        // month boundary
        let month: BTreeSet<_> = [d(2026, 11, 1), d(2026, 10, 31), d(2026, 10, 30)].into();
        assert_eq!(day_streak(&month, d(2026, 11, 1)), 3);

        assert_eq!(day_streak(&BTreeSet::new(), today), 0);

        let s = compute(31_991, 31_991, 14_628_000, &three, today, Some(1_240));
        assert_eq!((s.total_words_label.as_str(), s.wpm, s.day_streak, s.wait_label.as_str()), ("32.0K", 131, 3, "1.2s"));
    }
}
