//! The active alerts of NWS for a place, and how their answer is read into
//! the alert model.
//!
//! One request gives every active alert for the point. Its answer is read
//! leniently, item by item: an item that is not a warning of its own, such
//! as a test message or a withdrawal, is left out, and a field that does
//! not read falls back to another field or to nothing. Only an answer that
//! has no list of items at all is a data error, so that one broken field
//! never hides a warning.

use super::request::{Kind, ORIGIN, Requests};
use crate::cache::{MemoryCache, Moment, Use};
use crate::http::Transport;
use crate::i18n::fl;
use crate::provider::alerts::{Alert, AlertList, Level};
use crate::provider::{Answer, Place, ProviderError};
use crate::time::{Time, parse_iso};
use serde_json::{Map, Value};

/// The URL of the alert request for a place: the place text as the one
/// query parameter, its comma sent as it is.
pub fn alerts_url(place: &Place) -> String {
    format!("{ORIGIN}/alerts/active?point={}", place.text)
}

/// Gives the alerts of a place at `now`, asking for them unless the kept
/// answer is still fresh. An answer that does not read is not kept, so it
/// cannot replace the last good one. The caller binds `cache` to the place
/// first, since a cache keeps answers only for the place it is bound to.
pub fn fetch(
    transport: &dyn Transport,
    cache: &mut MemoryCache,
    place: &Place,
    now: Time,
) -> Result<AlertList, ProviderError> {
    let mut requests = Requests {
        transport: Some(transport),
        cache,
        now,
    };
    let answer = requests.get(Kind::Alerts, &alerts_url(place))?;
    read(&answer)
}

/// The alert list of the kept answer of a place, fresh or not.
pub fn cached(cache: &MemoryCache, place: &Place) -> Option<AlertList> {
    match cache.use_of(&alerts_url(place), Moment::Start) {
        Use::Kept(answer) => read(&answer).ok(),
        Use::Ask | Use::Missing => None,
    }
}

/// Checks that a body reads as an alert answer: a JSON object with a list
/// of items. The items themselves are never a reason to refuse it.
pub fn check(body: &[u8]) -> Result<(), ProviderError> {
    features(body).map(drop)
}

fn features(body: &[u8]) -> Result<Vec<Value>, ProviderError> {
    let data = |what: &str| ProviderError::Data(format!("alerts: {what}"));
    let value: Value = serde_json::from_slice(body).map_err(|_| data("not JSON"))?;
    let Value::Object(mut object) = value else {
        return Err(data("not an object"));
    };
    match object.remove("features") {
        Some(Value::Array(items)) => Ok(items),
        _ => Err(data("no list of features")),
    }
}

/// Reads an alert answer into its alert list, with the times of the answer.
///
/// Of two items with the same ID only the first is kept. The popup opens a
/// card and the panel silences a warning by its ID, so with two alerts of
/// one ID a single press would open both cards, and reading one would
/// silence the other. NWS never sends two, but a broken or merged answer
/// could.
pub fn read(answer: &Answer) -> Result<AlertList, ProviderError> {
    let items = features(&answer.body)?;
    let mut seen = std::collections::HashSet::new();
    let alerts = items
        .iter()
        .enumerate()
        .filter_map(|(index, item)| alert(index + 1, item))
        .filter(|alert| seen.insert(alert.id.clone()))
        .collect();
    Ok(AlertList {
        fetched_at: answer.fetched_at,
        fresh_until: answer.fresh_until,
        source: "NWS",
        alerts,
    })
}

/// The message types that are no warning of their own: a withdrawal of an
/// earlier alert, a receipt, and a report of an error in an earlier one.
/// Any other type, or none, is kept, so that no warning is lost to a type
/// that is not known here.
const NOT_A_WARNING: [&str; 3] = ["Cancel", "Ack", "Error"];

static ABSENT: Value = Value::Null;

/// The alert of one item, counted from 1 in the answer, or nothing when
/// the item is left out: when it is not an object, has no object of
/// properties, is not an actual alert (a test, an exercise, a system
/// message or a draft), or is one of the message types above.
fn alert(count: usize, item: &Value) -> Option<Alert> {
    let item = item.as_object()?;
    let properties = item.get("properties")?.as_object()?;
    let field = |name: &str| member(properties, name);
    if field("status").as_str() != Some("Actual") {
        return None;
    }
    if field("messageType")
        .as_str()
        .is_some_and(|kind| NOT_A_WARNING.contains(&kind))
    {
        return None;
    }
    let headline = one_line(field("headline"));
    let description = paragraphs(field("description"));
    Some(Alert {
        id: one_line(field("id"))
            .or_else(|| one_line(member(item, "id")))
            .unwrap_or_else(|| format!("alert-{count}")),
        title: one_line(field("event"))
            .or_else(|| headline.clone())
            .unwrap_or_else(|| fl!("alert-title-fallback")),
        level: level(field("severity")),
        start: alert_time(field("onset")).or_else(|| alert_time(field("effective"))),
        // NWS gives the end of the event in `ends` and the end of the
        // message in `expires`; only the first is the end of the event.
        end: alert_time(field("ends")),
        expires: alert_time(field("expires")),
        sent: alert_time(field("sent")),
        what: what_line(&description, headline.as_deref()),
        headline,
        description,
        instruction: paragraphs(field("instruction")),
        area: one_line(field("areaDesc")),
        sender: one_line(field("senderName")),
    })
}

fn member<'a>(object: &'a Map<String, Value>, name: &str) -> &'a Value {
    object.get(name).unwrap_or(&ABSENT)
}

/// A string with spaces, tabs, carriage returns and line feeds removed at
/// both ends; an empty result, or a value that is not a string, gives
/// nothing.
fn one_line(value: &Value) -> Option<String> {
    let text = value.as_str()?.trim_matches([' ', '\t', '\r', '\n']);
    (!text.is_empty()).then(|| text.to_owned())
}

/// The level of a severity: one of the four named levels in any letter
/// case, else `Unknown`, which also covers a severity outside the scale.
fn level(value: &Value) -> Level {
    one_line(value)
        .and_then(|text| Level::from_name(&text.to_ascii_lowercase()))
        .unwrap_or(Level::Unknown)
}

/// The paragraphs of a text. NWS wraps its lines by hand at about 70
/// characters and puts an empty line between paragraphs, so the lines of a
/// paragraph are joined with a space and the popup can wrap them to its own
/// width. Lines are trimmed of spaces and tabs, and a line that is empty
/// after the trim ends a paragraph. A value that is not a string gives no
/// paragraph.
fn paragraphs(value: &Value) -> Vec<String> {
    let Some(text) = value.as_str() else {
        return Vec::new();
    };
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut paragraphs = Vec::new();
    let mut lines: Vec<&str> = Vec::new();
    for line in text.split('\n') {
        let line = line.trim_matches([' ', '\t']);
        if line.is_empty() {
            if !lines.is_empty() {
                paragraphs.push(lines.join(" "));
                lines.clear();
            }
        } else {
            lines.push(line);
        }
    }
    if !lines.is_empty() {
        paragraphs.push(lines.join(" "));
    }
    paragraphs
}

/// How NWS starts the part of a warning that says what is coming. Its
/// other parts start the same way with `WHERE`, `WHEN` and `IMPACTS`.
const WHAT_PART: &str = "* WHAT...";

/// The line that says what an alert is: the first sentence of the first
/// paragraph of the description that starts with exactly `* WHAT...`, or
/// the headline when there is no such paragraph or that paragraph has no
/// text. A later paragraph of the same kind is not read, since the first
/// one is the one that NWS means as the summary.
///
/// A sentence ends at a full stop, an exclamation mark or a question mark
/// followed by a space, a tab or the end of the text, so that the stop in
/// `0.5` ends none. A sentence that ends early at an abbreviation such as
/// `a.m.` is accepted: NWS writes its times as `5 AM`, and the full text is
/// one press away.
fn what_line(description: &[String], headline: Option<&str>) -> Option<String> {
    let sentence = description
        .iter()
        .find_map(|paragraph| paragraph.strip_prefix(WHAT_PART))
        .map(first_sentence)
        .filter(|sentence| !sentence.is_empty());
    sentence.or_else(|| headline.map(str::to_owned))
}

/// The text up to and with the first mark that ends a sentence, or the
/// whole text with no such mark, trimmed of spaces and tabs.
fn first_sentence(text: &str) -> String {
    let text = text.trim_matches([' ', '\t']);
    let mut chars = text.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        let ends = matches!(c, '.' | '!' | '?')
            && chars
                .peek()
                .is_none_or(|&(_, next)| next == ' ' || next == '\t');
        if ends {
            return text[..at + c.len_utf8()]
                .trim_matches([' ', '\t'])
                .to_owned();
        }
    }
    text.to_owned()
}

/// Reads a time of an alert: `YYYY-MM-DDTHH:MM:SS`, an optional fraction
/// of a second, and `Z` or an offset written `+HH:MM` or `-HH:MM`, naming a
/// real date and time with no leap second. Any other form gives nothing:
/// a time without an offset would name a different instant in every time
/// zone, so it is not guessed at. The fraction is dropped.
fn alert_time(value: &Value) -> Option<Time> {
    const LAYOUT: &[u8; 19] = b"0000-00-00T00:00:00";
    let text = value.as_str()?;
    let bytes = text.as_bytes();
    if bytes.len() < LAYOUT.len()
        || !LAYOUT.iter().zip(bytes).all(|(&want, &got)| match want {
            b'0' => got.is_ascii_digit(),
            _ => got == want,
        })
    {
        return None;
    }
    // The first 19 bytes are ASCII, so the text can be cut after them.
    let (clock, mut rest) = text.split_at(LAYOUT.len());
    if let Some(fraction) = rest.strip_prefix('.') {
        let digits = fraction.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 {
            return None;
        }
        rest = &fraction[digits..];
    }
    let zone = rest.as_bytes();
    let zone_reads = zone == b"Z"
        || (zone.len() == 6
            && matches!(zone[0], b'+' | b'-')
            && zone[1..3].iter().all(u8::is_ascii_digit)
            && zone[3] == b':'
            && zone[4..].iter().all(u8::is_ascii_digit));
    if !zone_reads {
        return None;
    }
    // The checks of the date, the clock and the offset's range are those
    // of every other time the applet reads.
    parse_iso(&format!("{clock}{rest}")).map(|t| t.time)
}

#[cfg(test)]
mod tests;
