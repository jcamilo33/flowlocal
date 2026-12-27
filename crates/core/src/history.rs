//! Shapes the stored dictations into the day groups the Dictation screen lists.

use chrono::{DateTime, Duration, NaiveDate, TimeZone};
use serde::Serialize;

use crate::store::Dictation;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Row {
    pub id: String,
    pub text: String,
    pub time_label: String,
    pub has_audio: bool,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Group {
    /// Local day as `YYYY-MM-DD`; pages are merged on it.
    pub day: String,
    pub title: String,
    pub rows: Vec<Row>,
}

/// Groups dictations (already newest first) by local day.
pub fn group<Tz: TimeZone>(items: &[Dictation], now: &DateTime<Tz>) -> Vec<Group>
where
    Tz::Offset: std::fmt::Display,
{
    let today = now.date_naive();
    let mut groups: Vec<Group> = Vec::new();
    for item in items {
        let local = now.timezone().timestamp_millis_opt(item.created_at).single();
        let Some(local) = local else { continue };
        let day = local.date_naive();
        let row = Row {
            id: item.id.clone(),
            text: item.text.clone(),
            time_label: local.format("%-I:%M%P").to_string(),
            has_audio: item.audio_path.is_some(),
            created_at: item.created_at,
        };
        let key = day.format("%Y-%m-%d").to_string();
        match groups.last_mut() {
            Some(g) if g.day == key => g.rows.push(row),
            _ => groups.push(Group { day: key, title: day_title(day, today), rows: vec![row] }),
        }
    }
    groups
}

pub fn day_title(day: NaiveDate, today: NaiveDate) -> String {
    if day == today {
        "TODAY".to_string()
    } else if day == today - Duration::days(1) {
        "YESTERDAY".to_string()
    } else {
        day.format("%B %-d, %Y").to_string().to_uppercase()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::FixedOffset;

    fn at(tz: &FixedOffset, y: i32, mo: u32, d: u32, h: u32, mi: u32) -> i64 {
        tz.with_ymd_and_hms(y, mo, d, h, mi, 0).unwrap().timestamp_millis()
    }

    fn dictation(id: &str, created_at: i64, audio: bool) -> Dictation {
        Dictation {
            id: id.into(),
            text: format!("texto {id}"),
            raw_text: None,
            created_at,
            duration_ms: None,
            num_words: 2,
            app: None,
            language: None,
            source: "local".into(),
            audio_path: audio.then(|| format!("/tmp/{id}.wav")),
            latency_ms: None,
        }
    }

    #[test]
    fn groups_and_labels() {
        // São Paulo, UTC-3: the day boundary is local, not UTC.
        let tz = FixedOffset::west_opt(3 * 3600).unwrap();
        let now = tz.with_ymd_and_hms(2026, 11, 11, 10, 0, 0).unwrap();
        let items = vec![
            dictation("a", at(&tz, 2026, 11, 11, 9, 47), true),
            dictation("b", at(&tz, 2026, 11, 11, 0, 0), false),
            dictation("c", at(&tz, 2026, 11, 10, 23, 59), false),
            dictation("d", at(&tz, 2026, 11, 10, 13, 5), false),
            dictation("e", at(&tz, 2026, 11, 8, 12, 0), false),
        ];
        let groups = group(&items, &now);

        let titles: Vec<&str> = groups.iter().map(|g| g.title.as_str()).collect();
        assert_eq!(titles, vec!["TODAY", "YESTERDAY", "NOVEMBER 8, 2026"]);

        let ids: Vec<Vec<&str>> =
            groups.iter().map(|g| g.rows.iter().map(|r| r.id.as_str()).collect()).collect();
        assert_eq!(ids, vec![vec!["a", "b"], vec!["c", "d"], vec!["e"]]);

        assert_eq!(groups[0].rows[0].time_label, "9:47am");
        assert_eq!(groups[0].rows[1].time_label, "12:00am");
        assert_eq!(groups[1].rows[0].time_label, "11:59pm");
        assert_eq!(groups[1].rows[1].time_label, "1:05pm");
        assert_eq!(groups[2].rows[0].time_label, "12:00pm");

        assert!(groups[0].rows[0].has_audio);
        assert!(!groups[0].rows[1].has_audio);
        assert_eq!(groups[0].day, "2026-11-11");
    }

    #[test]
    fn empty_history_has_no_groups() {
        let tz = FixedOffset::east_opt(0).unwrap();
        let now = tz.with_ymd_and_hms(2026, 11, 11, 10, 0, 0).unwrap();
        assert!(group(&[], &now).is_empty());
    }
}
