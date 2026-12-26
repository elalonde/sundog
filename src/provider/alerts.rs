//! The alert model: the warnings, watches, advisories and statements that a
//! weather service has issued for an area that holds the place.
//!
//! The alerts are a model of their own, apart from the forecast, so that a
//! provider can give one without the other. Every provider maps its alerts
//! into this model, and the rest of the applet reads alerts only from it.
//! This file names no provider: the code that holds, orders and shows
//! alerts must work the same for every service.

use crate::time::Time;
use serde::Serialize;
use std::cmp::Ordering;

/// The alerts of one alert answer, in the order the provider gave them.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AlertList {
    /// When the applet received the answer.
    pub fetched_at: Time,
    /// Until when the cache counts that answer as fresh.
    pub fresh_until: Time,
    /// The short name of the service that wrote the alerts, which the popup
    /// names as the author of an alert's full statement. The provider gives
    /// it, so that the popup names no service itself.
    #[serde(skip)]
    pub source: &'static str,
    pub alerts: Vec<Alert>,
}

/// One alert. Every time is an instant in UTC; a value that the service
/// did not give, or gave in a form that does not read, is `None`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Alert {
    /// A text that names the alert within its list.
    pub id: String,
    /// A short name of the alert, such as `Freeze Warning`.
    pub title: String,
    pub level: Level,
    /// When the event that the alert warns of starts.
    pub start: Option<Time>,
    /// When the event ends.
    pub end: Option<Time>,
    /// When the message itself stops being valid. A service sends a new
    /// message before the old one expires, so this is often earlier than
    /// `end`, and it is never shown as the end of the event.
    pub expires: Option<Time>,
    /// When the service sent the alert.
    pub sent: Option<Time>,
    /// A one-line summary.
    pub headline: Option<String>,
    /// The line that says what the alert is, shown under its title. The
    /// provider makes it from its own text format, so that the code that
    /// shows it needs to know none.
    pub what: Option<String>,
    /// What the alert says, one text per paragraph.
    pub description: Vec<String>,
    /// What to do, one text per paragraph.
    pub instruction: Vec<String>,
    /// The areas that the alert covers, as one text.
    pub area: Option<String>,
    /// The name of the office that sent the alert.
    pub sender: Option<String>,
}

/// How serious an alert is: the severity scale of the Common Alerting
/// Protocol, which most alert services publish, so that every provider maps
/// to the same five values. A level compares greater than every level
/// below it, so the highest level of a list is its maximum.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Extreme,
    Severe,
    Moderate,
    Minor,
    /// The service gave no severity, or one outside the scale.
    Unknown,
}

impl Level {
    /// Every level, from the highest to the lowest.
    pub const ALL: [Level; 5] = [
        Level::Extreme,
        Level::Severe,
        Level::Moderate,
        Level::Minor,
        Level::Unknown,
    ];

    /// The name of the level, as the expected files write it: the results
    /// under `tests/data/expected/` that the tests compare with.
    pub fn name(self) -> &'static str {
        match self {
            Level::Extreme => "extreme",
            Level::Severe => "severe",
            Level::Moderate => "moderate",
            Level::Minor => "minor",
            Level::Unknown => "unknown",
        }
    }

    /// The level of a name, exactly as `name` writes it; any other text is
    /// no level.
    pub fn from_name(name: &str) -> Option<Level> {
        Level::ALL.into_iter().find(|level| level.name() == name)
    }

    /// The position of the level on the scale; a higher number is more
    /// serious. Written out rather than taken from the order of the
    /// variants, so that reordering the declaration cannot change it.
    fn rank(self) -> u8 {
        match self {
            Level::Extreme => 4,
            Level::Severe => 3,
            Level::Moderate => 2,
            Level::Minor => 1,
            Level::Unknown => 0,
        }
    }
}

/// How long an alert that gives neither an end nor an expiry stays active
/// after its list arrived: without a time of its own it would otherwise
/// stay on the panel for as long as no new answer came.
const UNDATED_ACTIVE_SECONDS: i64 = 86_400;

impl Alert {
    /// Whether the alert is active at `now`, in a list received at
    /// `fetched_at`. The end of the event counts first; with no end, the
    /// expiry of the message; with neither, a day after the list arrived.
    /// An alert whose end is `now` itself has ended.
    pub fn is_active(&self, now: Time, fetched_at: Time) -> bool {
        match self.end.or(self.expires) {
            Some(until) => now < until,
            None => now.seconds_since(fetched_at) < UNDATED_ACTIVE_SECONDS,
        }
    }

    /// The order in which alerts are shown: the higher level first, then
    /// the earlier start, then the earlier end, then the title and the ID.
    /// An alert with no start comes after every alert with one, and the
    /// same for the end, since an unknown time tells the reader less.
    fn shown_order(&self, other: &Alert) -> Ordering {
        fn known_first(a: Option<Time>, b: Option<Time>) -> Ordering {
            match (a, b) {
                (Some(a), Some(b)) => a.cmp(&b),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => Ordering::Equal,
            }
        }
        other
            .level
            .cmp(&self.level)
            .then_with(|| known_first(self.start, other.start))
            .then_with(|| known_first(self.end, other.end))
            // Rust compares strings by their UTF-8 bytes, which gives the
            // same order as comparing them by code point.
            .then_with(|| self.title.cmp(&other.title))
            .then_with(|| self.id.cmp(&other.id))
    }
}

impl AlertList {
    /// The alerts of the list that are active at `now`, in the order in
    /// which they are shown. The others stay in the list until a new list
    /// replaces it, but are never shown.
    pub fn active(&self, now: Time) -> Vec<&Alert> {
        let mut active: Vec<&Alert> = self
            .alerts
            .iter()
            .filter(|alert| alert.is_active(now, self.fetched_at))
            .collect();
        active.sort_by(|a, b| a.shown_order(b));
        active
    }
}

impl Ord for Level {
    fn cmp(&self, other: &Level) -> Ordering {
        self.rank().cmp(&other.rank())
    }
}

impl PartialOrd for Level {
    fn partial_cmp(&self, other: &Level) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Each level is above every level after it in the list from the
    // highest to the lowest, and below every level before it, so that
    // `unknown` is the lowest and `extreme` the highest.
    #[test]
    fn the_five_levels_compare_from_extreme_down_to_unknown() {
        for (i, high) in Level::ALL.into_iter().enumerate() {
            for (j, low) in Level::ALL.into_iter().enumerate() {
                assert_eq!(high.cmp(&low), j.cmp(&i), "{high:?} against {low:?}");
            }
        }
        assert_eq!(Level::ALL.into_iter().max(), Some(Level::Extreme));
        assert_eq!(Level::ALL.into_iter().min(), Some(Level::Unknown));
    }

    fn alert(id: &str, level: Level, start: Option<i64>, end: Option<i64>) -> Alert {
        Alert {
            id: id.to_owned(),
            title: "Warning".to_owned(),
            level,
            start: start.map(Time::from_unix),
            end: end.map(Time::from_unix),
            expires: None,
            sent: None,
            headline: None,
            what: None,
            description: Vec::new(),
            instruction: Vec::new(),
            area: None,
            sender: None,
        }
    }

    fn ids(list: &AlertList, now: i64) -> Vec<&str> {
        list.active(Time::from_unix(now))
            .into_iter()
            .map(|a| a.id.as_str())
            .collect()
    }

    // Alerts given in the reverse of the order in which they are shown come
    // out level first, then by start with no start last, then by end with
    // no end last, then by title and last by ID. Titles that differ only
    // past the ASCII range compare by code point, so `É` comes after `Z`.
    #[test]
    fn active_alerts_are_ordered_by_level_start_end_title_and_id() {
        let titled = |id: &str, title: &str| {
            let mut a = alert(id, Level::Minor, Some(100), Some(900));
            a.title = title.to_owned();
            a
        };
        // Two pairs of one level whose titles are in the opposite order to
        // their starts and to their ends, so that the start and then the end
        // decide before the title does.
        let severe = |id: &str, title: &str, start: i64, end: i64| {
            let mut a = alert(id, Level::Severe, Some(start), Some(end));
            a.title = title.to_owned();
            a
        };
        let given = vec![
            severe("same-start-a", "A", 300, 800),
            severe("same-start-b", "B", 300, 700),
            severe("later-a", "A", 200, 900),
            severe("earlier-b", "B", 100, 900),
            titled("t3", "Évacuation"),
            titled("t2", "Zone"),
            titled("t1b", "Advisory"),
            titled("t1a", "Advisory"),
            alert("no-end", Level::Moderate, Some(100), None),
            alert("late-end", Level::Moderate, Some(100), Some(800)),
            alert("early-end", Level::Moderate, Some(100), Some(700)),
            alert("no-start", Level::Moderate, None, Some(700)),
            alert("late", Level::Moderate, Some(200), Some(700)),
            alert("early", Level::Moderate, Some(100), Some(700)),
            alert("unknown", Level::Unknown, Some(0), Some(900)),
            alert("extreme", Level::Extreme, Some(300), Some(900)),
        ];
        let list = AlertList {
            fetched_at: Time::from_unix(0),
            fresh_until: Time::from_unix(60),
            source: "Almanac",
            alerts: given,
        };
        assert_eq!(
            ids(&list, 0),
            [
                "extreme",
                "earlier-b",
                "later-a",
                "same-start-b",
                "same-start-a",
                "early",
                "early-end",
                "late-end",
                "no-end",
                "late",
                "no-start",
                "t1a",
                "t1b",
                "t2",
                "t3",
                "unknown"
            ]
        );
    }

    // An alert is active until its end, or with no end until its expiry,
    // and is gone at that moment itself; the end counts over an earlier
    // expiry. One with neither stays active for less than a day after its
    // list arrived. Alerts that are not active stay in the list.
    #[test]
    fn an_alert_is_active_until_its_end_else_its_expiry_else_a_day() {
        let mut expiring = alert("expiring", Level::Severe, None, None);
        expiring.expires = Some(Time::from_unix(500));
        let mut ends_later = alert("ends-later", Level::Severe, None, Some(800));
        ends_later.expires = Some(Time::from_unix(400));
        let list = AlertList {
            fetched_at: Time::from_unix(100),
            fresh_until: Time::from_unix(160),
            source: "Almanac",
            alerts: vec![
                alert("ending", Level::Severe, None, Some(300)),
                expiring,
                ends_later,
                alert("undated", Level::Severe, None, None),
            ],
        };
        let all = ["ending", "ends-later", "expiring", "undated"];
        assert_eq!(ids(&list, 299), all);
        assert_eq!(ids(&list, 300), ["ends-later", "expiring", "undated"]);
        assert_eq!(ids(&list, 499), ["ends-later", "expiring", "undated"]);
        assert_eq!(ids(&list, 500), ["ends-later", "undated"]);
        assert_eq!(ids(&list, 800), ["undated"]);
        assert_eq!(ids(&list, 100 + 86_399), ["undated"]);
        assert!(ids(&list, 100 + 86_400).is_empty());
        assert_eq!(list.alerts.len(), 4);
    }

    // The five names read back as their levels and are written the same way
    // in the expected files; any other text, the service's own spelling
    // with a capital letter among them, is no level.
    #[test]
    fn only_the_five_names_are_levels() {
        let names: Vec<&str> = Level::ALL.into_iter().map(Level::name).collect();
        assert_eq!(names, ["extreme", "severe", "moderate", "minor", "unknown"]);
        for level in Level::ALL {
            assert_eq!(Level::from_name(level.name()), Some(level));
            assert_eq!(serde_json::to_value(level).unwrap(), level.name());
        }
        for other in ["Extreme", "SEVERE", "catastrophic", "warning", " minor", ""] {
            assert_eq!(Level::from_name(other), None, "{other:?}");
        }
    }
}
