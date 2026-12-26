//! The provider for the Open-Meteo forecast API, `api.open-meteo.com`.
//!
//! The service answers for any place on Earth with one request: the
//! current conditions, the hours and the days of a week, in the place's own
//! time zone. A round makes that request unless the kept answer is still
//! fresh. The service gives no alerts, no station and no text of its own.

mod answer;
mod model;
#[cfg(test)]
mod model_tests;
mod periods;
mod request;
#[cfg(test)]
mod tests;
// The provider layer shows the words of the weather codes in the language
// in use, so it reads the table of the codes.
pub(super) mod wmo;

use super::{Forecast, Place, Provider, ProviderError, UnlessAbandoned};
use crate::cache::MemoryCache;
use crate::http::Transport;
use crate::time::Time;
use request::KIND;
use std::sync::atomic::AtomicBool;

/// The ID of the licence of Open-Meteo's data, which stays as it is in
/// every language.
const LICENCE: &str = "CC BY 4.0";

/// The Open-Meteo provider, with the transport its requests go through.
pub struct OpenMeteo {
    transport: Box<dyn Transport>,
}

impl OpenMeteo {
    pub fn new(transport: Box<dyn Transport>) -> OpenMeteo {
        OpenMeteo { transport }
    }
}

impl Provider for OpenMeteo {
    fn identity(&self) -> &'static str {
        "open-meteo"
    }

    fn kinds(&self) -> &'static [&'static str] {
        &[KIND]
    }

    fn source(&self) -> crate::about::Source {
        // The licence of the data asks for credit, a link to the licence
        // and a note of the changes made: the attribution holds all three,
        // with the credit and the licence as links.
        crate::about::Source {
            title: || crate::i18n::fl!("about-source-forecast"),
            name: || crate::i18n::fl!("about-source-name-om"),
            copied_name: super::full_name(self.identity()),
            attribution: || {
                crate::i18n::fl!(
                    "about-attribution-om",
                    credit = crate::i18n::fl!("popup-source-credit"),
                    licence = LICENCE.to_owned()
                )
            },
            links: || {
                vec![
                    (
                        crate::i18n::fl!("popup-source-credit"),
                        "https://open-meteo.com/",
                    ),
                    (
                        LICENCE.to_owned(),
                        "https://creativecommons.org/licenses/by/4.0/",
                    ),
                ]
            },
        }
    }

    fn fetch(
        &self,
        place: &Place,
        now: Time,
        cache: &mut MemoryCache,
        abandoned: &AtomicBool,
    ) -> Result<Forecast, ProviderError> {
        let transport = UnlessAbandoned::new(self.transport.as_ref(), abandoned);
        round(Some(&transport), cache, place, now)
    }

    fn reads_as(&self, kind: &str, body: &[u8]) -> bool {
        kind == KIND && answer::read(body).is_ok()
    }

    fn cached_model(&self, place: &Place, now: Time, cache: &mut MemoryCache) -> Option<Forecast> {
        round(None, cache, place, now).ok()
    }
}

/// The model of the recorded answer `file`, a path under the test data read
/// through the overlay of version 0.2, made at the moment the answer arrived
/// and fresh for the provider's lifetime, for the tests of the code that
/// shows a model of this provider.
#[cfg(test)]
pub(crate) fn recorded_model(file: &str) -> Forecast {
    let fetched_at = crate::testing::v02::answered_at(file);
    let body = crate::testing::v02::recorded(file).body;
    model_with(body, fetched_at, fetched_at)
}

/// The model of an answer with the body `body` at `now`, the answer fresh
/// for the provider's lifetime from `fetched_at`.
#[cfg(test)]
fn model_with(body: Vec<u8>, fetched_at: Time, now: Time) -> Forecast {
    let read = answer::read(&body).unwrap();
    let answer = super::Answer {
        body,
        fetched_at,
        fresh_until: fetched_at.plus(request::LIFETIME_SECONDS),
    };
    model::model(&read, &answer, now)
}

/// One round for a place: the forecast answer, kept or new, and the model
/// made from it at `now`. With no transport only the kept answer is used,
/// fresh or not.
fn round(
    transport: Option<&dyn Transport>,
    cache: &mut MemoryCache,
    place: &Place,
    now: Time,
) -> Result<Forecast, ProviderError> {
    let (answer, body) = request::get(transport, cache, place, now)?;
    Ok(model::model(&body, &answer, now))
}
