//! The provider for the US National Weather Service, `api.weather.gov`.
//!
//! NWS has no single forecast request: a round asks for the grid point of
//! the place, then for the forecasts, grid data and observations that the
//! point names. This folder holds those requests and how their answers are
//! read into the forecast model, and the request for the active alerts of
//! the place and how its answer is read into the alert model.

#[cfg(test)]
mod alert_rounds;
mod alerts;
#[cfg(test)]
mod cache_files;
mod condition;
#[cfg(test)]
mod edge_tests;
mod grid;
mod model;
#[cfg(test)]
mod place_change;
mod quantity;
#[cfg(test)]
mod refresh_rounds;
mod request;
mod round;

use request::Kind;

/// The recorded rounds of Denver and Leadville, for the tests of other
/// modules that run this provider without the network.
#[cfg(test)]
pub(crate) mod recorded {
    pub(crate) use super::place_change::{LEADVILLE, LEADVILLE_ALERTS};
    pub(crate) use super::round::tests::{DENVER, DENVER_ALERTS, Desk, POINTS, denver_now};
}

use super::{AlertList, AlertProvider, Forecast, Place, Provider, ProviderError, UnlessAbandoned};
use crate::cache::MemoryCache;
use crate::http::Transport;
use crate::time::Time;
use std::sync::atomic::AtomicBool;

/// The NWS provider, with the transport its requests go through.
pub struct Nws {
    transport: Box<dyn Transport>,
}

impl Nws {
    pub fn new(transport: Box<dyn Transport>) -> Nws {
        Nws { transport }
    }
}

impl Provider for Nws {
    fn identity(&self) -> &'static str {
        "nws"
    }

    fn kinds(&self) -> &'static [&'static str] {
        &Kind::NAMES
    }

    fn source(&self) -> crate::about::Source {
        crate::about::Source {
            title: || crate::i18n::fl!("about-source-forecast-alerts"),
            // The service's own name, which stays as it is in every
            // language.
            name: || "US National Weather Service (api.weather.gov)".to_owned(),
            copied_name: crate::provider::full_name(self.identity()),
            attribution: || crate::i18n::fl!("about-attribution-nws"),
            links: crate::about::no_links,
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
        round::round(&transport, cache, place, now)
    }

    fn reads_as(&self, kind: &str, body: &[u8]) -> bool {
        Kind::from_name(kind).is_some_and(|kind| model::check(kind, body).is_ok())
    }

    fn cached_model(&self, place: &Place, now: Time, cache: &mut MemoryCache) -> Option<Forecast> {
        round::cached_round(cache, place, now).ok()
    }

    fn alerts(&self) -> Option<&dyn AlertProvider> {
        Some(self)
    }
}

impl AlertProvider for Nws {
    fn alert_kind(&self) -> &'static str {
        Kind::Alerts.name()
    }

    fn fetch_alerts(
        &self,
        place: &Place,
        now: Time,
        cache: &mut MemoryCache,
        abandoned: &AtomicBool,
    ) -> Result<AlertList, ProviderError> {
        let transport = UnlessAbandoned::new(self.transport.as_ref(), abandoned);
        alerts::fetch(&transport, cache, place, now)
    }

    fn cached_alerts(&self, place: &Place, cache: &MemoryCache) -> Option<AlertList> {
        alerts::cached(cache, place)
    }
}

/// The Denver model at the time of its expected file, for the tests of the
/// parts of the applet that read a model.
#[cfg(test)]
pub fn denver_model() -> super::Forecast {
    model_tests::denver()
}

/// The Leadville model at the time of its expected file.
#[cfg(test)]
pub fn leadville_model() -> super::Forecast {
    model_tests::leadville()
}

/// The alert list of a recorded alert answer, a path under the test data
/// read through the overlay of version 0.2, as if it had arrived at
/// `fetched_at`.
#[cfg(test)]
pub fn recorded_alerts_v02(file: &str, fetched_at: Time) -> AlertList {
    let file = crate::testing::overlay(file);
    let answer = super::Answer {
        body: std::fs::read(&file).unwrap(),
        fetched_at,
        fresh_until: fetched_at.plus(60),
    };
    alerts::read(&answer).unwrap_or_else(|e| panic!("{}: {e:?}", file.display()))
}

#[cfg(test)]
mod model_tests;
