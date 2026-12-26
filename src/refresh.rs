//! The forecast that the panel shows, and the work that keeps it current.
//!
//! `Refresh` holds the settings, the schedule, the memory cache and the
//! last model. It never waits: each change of the settings, each tick of
//! the clocks and each end of a background job is a quick change of memory
//! that may hand back a new job, which the applet runs on another thread
//! while the panel keeps answering. A job is one of four kinds of work: the
//! start-up read of the disk cache, the forecast requests of one round, the
//! alert request that ends a round once its forecast is applied, or the
//! check of the area of another saved place. The first three carry the
//! memory cache with them and give it back when they end, and only one of
//! them runs at a time. An area check starts only while none of them runs,
//! with an empty memory cache of its own, so that a round that comes due
//! never waits for it. A change of place abandons the job that runs and
//! the area checks, whose results are then dropped, and starts the round
//! of the new place at once.

use std::panic::{AssertUnwindSafe, catch_unwind};
#[cfg(test)]
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

mod alerts;
use alerts::{AlertEffect, AlertEvent, AlertsFrom};
pub use alerts::{PlaceAlerts, Unsupported};
mod data;
pub use data::Data;
use data::{DataEffect, DataEvent};
mod jobs;
pub use jobs::Abandon;
use jobs::{
    CheckEffect, CheckEvent, Checks, Due, Kind, RoundEnd, Slot, SlotEffect, SlotEvent, Start,
};

use crate::about::RunEvent;
use crate::cache::{self, MemoryCache};
use crate::config::Settings;
use crate::config::{PlaceEntry, PlacesWrite};
use crate::disk_cache::{self, DiskCache};
use crate::places;
use crate::popup::{Clock, DecimalMark};
#[cfg(test)]
use crate::provider::Provider;
#[cfg(test)]
use crate::provider::alerts::Alert;
use crate::provider::{AlertList, Area, Forecast, Place, ProviderError, Providers, Through};
use crate::schedule::{
    Clocks, Effect, Event, Outcome, Pause, PauseEffect, PauseEvent, PollFacts, Schedule, error_wait,
};
use crate::system::System;
use crate::time::Time;
use crate::units::Unit;
use crate::view;
use crate::viewed::{self, Viewed};

/// Work that touches the disk or the network, to run off the applet's
/// update and view.
#[derive(Clone)]
pub struct Job {
    work: Work,
    providers: Providers,
    /// The cache files of each provider, in the order of the providers.
    disks: Vec<Option<DiskCache>>,
    /// The provider of the place when the job was made, by its index, or
    /// none while the default waits for the area.
    provider: Option<usize>,
    /// The provider whose alerts the place gets when the job was made, by
    /// its index, or none when it gets no alerts. It may differ from
    /// `provider`: its alert file and alert request are then its own.
    alert_provider: Option<usize>,
    /// The source and the area of the place, which say what an answer of
    /// its area gives; none with no entry for the place.
    state: Option<places::SourceArea>,
    /// Whether the round asks the area of the place first.
    ask_area: bool,
    place: Place,
    cache: MemoryCache,
    /// The job's number, which its result carries back, so that the result
    /// of an abandoned job is known when it arrives.
    id: u64,
    /// The number of the alert provider of the place when the job was
    /// made, which its result carries back: alerts that come back with
    /// another number are of an earlier place or provider.
    alerts_number: u64,
    /// Set when the place, or the alert provider of an alert request,
    /// changed while the job ran. The job then writes none of its answers
    /// to disk; its requests may still be open, and are left to end.
    abandoned: Abandon,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Work {
    /// Read the usable cache files and make a model and an alert list from
    /// them.
    Load,
    /// Run the forecast requests of one round.
    Round,
    /// Run the alert request that ends a round, once its forecast is
    /// applied, so that a slow alert answer never holds back the forecast.
    Alerts,
    /// Ask the area of a place other than the current one, after a round
    /// ended, with a request of its own that no cache keeps.
    Check,
}

impl std::fmt::Debug for Job {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Job")
            .field("work", &self.work)
            .field("place", &self.place.text)
            .finish()
    }
}

/// What a job gives back: the memory cache, and what the job made.
#[derive(Clone, Debug)]
pub struct Done {
    id: u64,
    alerts_number: u64,
    place: Place,
    cache: MemoryCache,
    given: Given,
    /// The wall-clock time at which the job ran.
    ran_at: Time,
}

#[derive(Clone, Debug)]
enum Given {
    /// The model of the cached answers when they were enough, and the
    /// alert list of the cached alert answer when there was one.
    Load {
        model: Option<Forecast>,
        alerts: Option<AlertList>,
        /// The area that a usable point file on disk gave a place whose
        /// area was not known.
        area: Option<Area>,
    },
    /// What a round gave.
    Round {
        /// The answer of the area check that the round made first, when
        /// it made one.
        area: Option<Result<Area, ProviderError>>,
        /// The model of the round, or its error; none when the round
        /// stopped after the area check, because the check failed or gave
        /// the place another provider.
        forecast: Option<Result<Forecast, ProviderError>>,
        /// The provider that the round asked, by its index.
        used: Option<usize>,
    },
    /// The alert list of a round, or the alert error.
    Alerts(Result<AlertList, ProviderError>),
    /// The answer of the area check of a place other than the current one.
    Check(Result<Area, ProviderError>),
}

impl Given {
    /// A read at start that found nothing to use: no model, no alerts and
    /// no area.
    fn nothing_loaded() -> Self {
        Given::Load {
            model: None,
            alerts: None,
            area: None,
        }
    }
}

impl Done {
    /// Whether the job was the start-up read of the disk cache.
    pub fn is_load(&self) -> bool {
        matches!(self.given, Given::Load { .. })
    }
}

impl Job {
    /// The job's number, which a job that ends without a result reports.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// Runs the job at the current wall-clock time.
    pub fn run(self) -> Done {
        self.run_at(Time::now())
    }

    /// Runs the job with `now` as the wall-clock time of its requests and
    /// its model. A panic inside the provider is caught and taken as a
    /// failed round with an empty cache, so that the refresh goes on. In
    /// the tests the panic goes on instead: there it is a failed assertion
    /// or a request outside the test's scenario, and taken as a failed
    /// round it would let a test that expects a failed round pass.
    pub fn run_at(self, now: Time) -> Done {
        let Job {
            work,
            providers,
            disks,
            provider,
            alert_provider,
            state,
            ask_area,
            place,
            mut cache,
            id,
            alerts_number,
            abandoned,
        } = self;
        // The job's copies of the cache files carry its flag, so that a
        // read at start abandoned by a change of place removes nothing.
        let disk = |index: usize| {
            disks
                .get(index)
                .cloned()
                .flatten()
                .map(|d| d.in_job(&abandoned))
        };
        let abandoned = abandoned.flag();
        let ran = catch_unwind(AssertUnwindSafe(|| match work {
            Work::Load => match provider {
                Some(index) => {
                    // The alert file of another provider that gives the
                    // place its alerts stays for that provider to read;
                    // every other file of another provider goes.
                    let lender = alert_provider.filter(|a| *a != index);
                    let kept: Vec<String> = lender
                        .and_then(|a| {
                            let alerts = providers.all()[a].alerts()?;
                            Some(disk(a)?.file_name(alerts.alert_kind()))
                        })
                        .into_iter()
                        .collect();
                    let provider = providers.all()[index].as_ref();
                    let model = disk_cache::load_keeping(
                        provider,
                        disk(index).as_ref(),
                        &place,
                        now,
                        &mut cache,
                        &kept,
                    );
                    let alerts = match lender {
                        Some(a) => disk_cache::lent_alerts_at_start(
                            providers.all()[a].as_ref(),
                            disk(a).as_ref(),
                            &place,
                            now,
                            &mut cache,
                        ),
                        None if alert_provider.is_some() => {
                            disk_cache::alerts_at_start(provider, &place, &cache)
                        }
                        None => None,
                    };
                    Given::Load {
                        model,
                        alerts,
                        area: None,
                    }
                }
                None => load_area_not_known(&providers, &disk, &place, now, &mut cache),
            },
            Work::Round => round(
                &providers,
                &disk,
                (provider, state, ask_area),
                &place,
                now,
                &mut cache,
                abandoned,
            ),
            // The refresh makes this job only for a place with an alert
            // provider; a provider that gives no alerts gets no request.
            Work::Alerts => Given::Alerts(
                match alert_provider.and_then(|i| providers.all()[i].alerts()) {
                    Some(alerts) => disk_cache::alerts_round(
                        alerts,
                        alert_provider.and_then(disk).as_ref(),
                        &place,
                        now,
                        &mut cache,
                        abandoned,
                    ),
                    None => Err(ProviderError::Data("no alerts".to_owned())),
                },
            ),
            // The check of another place sends its one request even when
            // it is abandoned meanwhile; only its answer is dropped.
            Work::Check => {
                Given::Check(providers.area(&place, now, Through::Own(&AtomicBool::new(false))))
            }
        }));
        match ran {
            Ok(given) => Done {
                id,
                alerts_number,
                place,
                cache,
                given,
                ran_at: now,
            },
            Err(panic) => {
                if cfg!(test) {
                    std::panic::resume_unwind(panic);
                }
                let stopped = match work {
                    Work::Load => "the read at start",
                    Work::Round => "a round",
                    Work::Alerts => "an alert request",
                    Work::Check => "an area check",
                };
                crate::log(&format!("{stopped} stopped on an internal error"));
                let internal = || ProviderError::Data("internal error".to_owned());
                Done {
                    id,
                    alerts_number,
                    place,
                    cache: MemoryCache::new(),
                    given: match work {
                        Work::Load => Given::nothing_loaded(),
                        Work::Round => Given::Round {
                            area: None,
                            forecast: Some(Err(internal())),
                            used: provider,
                        },
                        Work::Alerts => Given::Alerts(Err(internal())),
                        Work::Check => Given::Check(Err(internal())),
                    },
                    ran_at: now,
                }
            }
        }
    }
}

/// The start from the disk of a place at the default whose area is not
/// known. A usable point file of the place, kept by the provider whose
/// point request decides the area, says that the place is inside that
/// area: the files of that provider then give the model and the alerts, as
/// before the place had a source. With none, the place has no provider
/// yet: every cache file goes, and the first round asks the area.
fn load_area_not_known(
    providers: &Providers,
    disk: &dyn Fn(usize) -> Option<DiskCache>,
    place: &Place,
    now: Time,
    cache: &mut MemoryCache,
) -> Given {
    let Some(index) = providers.of(None, Area::Inside) else {
        return Given::nothing_loaded();
    };
    let provider = providers.all()[index].as_ref();
    let files = disk(index);
    let model = disk_cache::load_at_start(provider, files.as_ref(), place, now, cache);
    if providers.area(place, now, Through::Kept(cache)) == Ok(Area::Inside) {
        return Given::Load {
            model,
            alerts: disk_cache::alerts_at_start(provider, place, cache),
            area: Some(Area::Inside),
        };
    }
    // Loading has removed the files of every other provider and every
    // file that cannot be used; the usable files of this provider go too.
    if let Some(files) = files {
        files.remove_kinds(provider.kinds());
    }
    cache.step(cache::Event::Emptied);
    Given::nothing_loaded()
}

/// One round of the current place. When its area is not known and may be
/// asked, the round asks it first: for a place at the default, or at the
/// provider whose point request is the check, that request goes through
/// the cache as the first request of the round, and its failure fails the
/// round; for a place at another source it is a request of its own, whose
/// failure the round passes over. A place held outside that asks again
/// asks by a request of its own too, whatever its source: its forecast
/// comes from the other provider, whose round the check must not fail.
/// Then the round asks the forecast of the provider that the source and
/// the area give.
fn round(
    providers: &Providers,
    disk: &dyn Fn(usize) -> Option<DiskCache>,
    (provider, state, ask_area): (Option<usize>, Option<places::SourceArea>, bool),
    place: &Place,
    now: Time,
    cache: &mut MemoryCache,
    abandoned: &AtomicBool,
) -> Given {
    let mut used = provider;
    let mut area = None;
    if ask_area {
        let source = state.and_then(|s| s.source.text());
        let outside = state.is_some_and(|s| s.area == Area::Outside);
        let through_round = providers.checks_through_round(source) && !outside;
        let answer = if through_round {
            providers.area(place, now, Through::Cache(cache, abandoned))
        } else {
            providers.area(place, now, Through::Own(abandoned))
        };
        match &answer {
            Ok(known) => {
                // The answer gives the place the source and the area that
                // the refresh will write for it, so that the round asks the
                // forecast of the provider the place will have: a place at
                // the provider whose point request is the check goes back
                // to the default when that request says outside. Asking its
                // forecast anyway would send the same point request again
                // for the same 404.
                let of = places::EntryOf {
                    current: true,
                    with_others: false,
                };
                let answered = places::SourceEvent::AreaAnswered(*known);
                let (next, _) = places::source_step(state, answered, of);
                used = match next {
                    Some(next) => providers.of(next.source.text(), next.area),
                    None => providers.of(source, *known),
                };
                // A place that had a provider and gets another one by
                // this answer changes provider, which starts a round of
                // its own; this round stops here.
                if provider.is_some() && used != provider {
                    return Given::Round {
                        area: Some(answer),
                        forecast: None,
                        used,
                    };
                }
            }
            Err(_) if through_round => {
                // The failed check ends the requests of this round; what
                // they owe the disk goes to the files of the provider whose
                // point request the check was, so none passes to the next
                // job.
                let checker = providers.of(None, Area::Inside).and_then(disk);
                disk_cache::end_requests(checker.as_ref(), cache, abandoned);
                return Given::Round {
                    area: Some(answer),
                    forecast: None,
                    used,
                };
            }
            Err(_) => {}
        }
        area = Some(answer);
    }
    let forecast = used.map(|index| {
        disk_cache::round(
            providers.all()[index].as_ref(),
            disk(index).as_ref(),
            place,
            now,
            cache,
            abandoned,
        )
    });
    Given::Round {
        area,
        forecast,
        used,
    }
}

/// The answers of the area that changed the list of places, from the
/// answer until the settings file is seen to hold them.
///
/// An answer changes the refresh's copy of the settings at once, and the
/// applet writes the list later. A reading of the file taken before that
/// write lands still holds the old area; taken whole, it would undo the
/// answer, change the provider of the place back, and start its rounds
/// over. Each reading therefore gets the answers that it does not hold yet
/// applied again.
#[derive(Debug, Default)]
struct AreasAhead {
    /// The writes of the list that the answers made, which the applet has
    /// not taken yet, in the order they were made.
    writes: Vec<PlacesWrite>,
    /// The place text and the area of each answer that no reading has
    /// shown yet, one per place: a later answer replaces an earlier one.
    answers: Vec<(String, Area)>,
}

impl AreasAhead {
    /// Keeps an answer of the area of the place `text` and the write of
    /// the list that it made.
    fn answered(&mut self, text: &str, area: Area, write: PlacesWrite) {
        self.writes.push(write);
        self.answers.retain(|(held, _)| held != text);
        self.answers.push((text.to_owned(), area));
    }

    /// `reading` with each answer that it does not hold yet applied again.
    /// An answer that the reading holds already, as it does once the write
    /// has landed, and one whose place has left the list are dropped,
    /// since applying it would write nothing.
    fn applied_to(&mut self, reading: Settings) -> Settings {
        let mut settings = reading;
        self.answers.retain(
            |(text, area)| match places::answer_area(&settings, text, *area) {
                Some((write, _)) => {
                    settings = write.applied_to(&settings);
                    true
                }
                None => false,
            },
        );
        settings
    }
}

/// How long a place held outside the area waits before it asks its area
/// again: a day of the boot clock, which counts a suspend.
const OUTSIDE_ASKS_AFTER: Duration = Duration::from_secs(86_400);

/// When each place held outside the area last learned that area in this
/// run, by the boot clock, so that it asks again a day later.
///
/// A place that one fault of the service put outside would otherwise keep
/// the other provider and no US alerts for good, since a known area is not
/// asked again. The times live in memory only: the settings file has no
/// field for them, and the boot clock starts again at each boot. A place
/// with no time here has not asked since the start, and so asks once after
/// it; on a machine shut down every night a day counted from the start
/// would never pass.
#[derive(Debug, Default)]
struct OutsideDays {
    /// The place text and the time of the answer that gave or kept the
    /// area outside, or of the reading of the settings that changed it to
    /// outside, one per place.
    learned: Vec<(String, Duration)>,
}

impl OutsideDays {
    /// The place `text` learned at `boot` that it lies outside the area.
    fn learned(&mut self, text: &str, boot: Duration) {
        self.learned.retain(|(held, _)| held != text);
        self.learned.push((text.to_owned(), boot));
    }

    /// Whether the place `text`, held outside, may ask its area again at
    /// `boot`: it has not asked since the start, or a day has passed.
    fn due(&self, text: &str, boot: Duration) -> bool {
        self.learned
            .iter()
            .find(|(held, _)| held == text)
            .is_none_or(|(_, at)| boot.saturating_sub(*at) >= OUTSIDE_ASKS_AFTER)
    }
}

/// What changed the settings, for the state of the alerts to hear.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SettingsChange {
    /// A new place, a new forecast provider of the place, or the first
    /// reading with a place: the alerts start over.
    NewPlace,
    /// A reading of the settings that kept the place and its forecast
    /// provider; only the switch that lends US alerts to other sources can
    /// change where the alerts come from.
    Read,
    /// An answer of the area that kept the place and its forecast
    /// provider.
    Area,
}

/// The state of the forecast and of its refresh.
pub struct Refresh {
    providers: Providers,
    /// The cache files of each provider, in the order of the providers.
    disks: Vec<Option<DiskCache>>,
    /// The checks of the area of the other places, and the hold that a
    /// pause of the area's service puts on them.
    checks: Checks,
    /// The answers of the area that the settings file may not hold yet,
    /// with the writes of the list that the applet has not taken.
    areas: AreasAhead,
    /// When each place held outside the area asks its area again.
    outside: OutsideDays,
    /// The settings as last read, or their defaults until the first
    /// reading; `data` tells which.
    settings: Settings,
    /// The unit, clock and decimal mark that the settings on "System
    /// settings" take.
    system: System,
    schedule: Schedule,
    /// The job in flight, or the memory cache while none runs.
    slot: Slot,
    /// Whether the settings were read and give a place, with the model and
    /// the error of the last round. Only `Data::step` changes it.
    data: Data,
    /// Whether the place gets alerts, with the alert list, the alert error
    /// and its wait. Only `PlaceAlerts::step` changes it. An alert error
    /// fails no round, and its wait holds back the alert requests alone,
    /// so that the rounds still ask for the forecast.
    alerts: PlaceAlerts,
    /// The number of the alert provider of the current place, which each
    /// job carries from its start; the steps of `alerts` raise it.
    alerts_number: u64,
    /// The plan of the rounds that ask the alerts alone while the
    /// forecast's service asked for a pause.
    pause: Pause,
    /// The number of the last job or area check started.
    last_job: u64,
    /// The alerts that the user has read, of every place, and whether the
    /// file that keeps them has been read.
    viewed: viewed::State,
    /// The writes and the removal of the file of the read alerts that the
    /// changes of `viewed` ask for, which the applet hands to the store.
    viewed_effects: Vec<viewed::Effect>,
    /// While the applet handles a message with the popup open, its reading
    /// of the wall clock: an alert list of the current place held then is
    /// shown to the user at once, so its active alerts are read.
    popup_open_at: Option<Time>,
    /// What each provider did in this run, in the order of the providers,
    /// for the About page. A change of place keeps it, since it tells of
    /// the provider and not of one place; only the result of the forecast
    /// is dropped when the provider stops being the forecast provider of
    /// any listed place.
    sources: Vec<crate::about::SourceState>,
    /// When the first read of the disk cache in this run ran. Every copy it
    /// read was kept by an earlier run, so an answer older than this time
    /// is no answer of this run.
    loaded_at: Option<Time>,
}

impl Refresh {
    /// A refresh that does nothing until the settings arrive.
    #[cfg(test)]
    pub fn new(provider: Arc<dyn Provider>, disk: Option<DiskCache>) -> Refresh {
        Refresh::over(Providers::single(provider), vec![disk])
    }

    /// A refresh that chooses among `providers` by the source and the area
    /// of the current place, with the cache files of each in `folder`.
    pub fn with_providers(providers: Providers, folder: Option<std::path::PathBuf>) -> Refresh {
        let disks = providers
            .all()
            .iter()
            .map(|p| folder.clone().map(|f| DiskCache::new(f, p.identity())))
            .collect();
        Refresh::over(providers, disks)
    }

    fn over(providers: Providers, disks: Vec<Option<DiskCache>>) -> Refresh {
        Refresh {
            disks,
            checks: Checks::default(),
            areas: AreasAhead::default(),
            outside: OutsideDays::default(),
            settings: Settings::default(),
            system: System::default(),
            schedule: Schedule::new(crate::config::DEFAULT_REFRESH_MINUTES),
            slot: Slot::default(),
            data: Data::NotStarted,
            alerts: PlaceAlerts::NoPlace,
            alerts_number: 0,
            pause: Pause::NoPause,
            last_job: 0,
            viewed: viewed::State::default(),
            viewed_effects: Vec::new(),
            popup_open_at: None,
            sources: vec![Default::default(); providers.all().len()],
            loaded_at: None,
            providers,
        }
    }

    /// The alert list of the configured place, active alerts or not, when
    /// an alert answer has read for it.
    #[cfg(test)]
    pub fn alerts(&self) -> Option<&AlertList> {
        self.alerts.list()
    }

    /// The alerts to show at `now`: the active ones, in the order in which
    /// they are shown. Computed again at each call, so that an alert that
    /// has ended goes at the next tick with no new answer.
    // The panel and the popup work the active alerts out from `alerts`
    // themselves, with the same rule, at the clock they are drawn at; only
    // the tests read this, so it is not built into the applet.
    #[cfg(test)]
    pub fn active_alerts(&self, now: Time) -> Vec<&Alert> {
        self.alerts().map_or(Vec::new(), |list| list.active(now))
    }

    /// Holds `alerts` and then `error` as the end of an alert request of
    /// the current place would, through the same steps, so that a test of
    /// what shows them needs no round. A place without alerts takes
    /// neither, as it would take no answer.
    #[cfg(test)]
    pub fn hold_alerts(&mut self, alerts: Option<AlertList>, error: Option<ProviderError>) {
        // The one provider of most tests gives no alerts, so their place
        // has no alert provider; the test stands for a place that has one.
        if self.alerts == PlaceAlerts::NoAlertProvider {
            let to = AlertsFrom::Provider(0);
            self.alerts_step(AlertEvent::ProviderChanged { to, switch: false });
        }
        let number = self.alerts_number;
        if let Some(list) = alerts {
            self.alerts_step(AlertEvent::Answer { number, list });
        }
        if let Some(error) = error {
            let wait = None;
            self.alerts_step(AlertEvent::Error {
                number,
                error,
                wait,
            });
        }
    }

    /// Hands one event to the state of the alerts, and gives its effect. A
    /// new list makes the read alerts drop the IDs of this place that the
    /// list no longer holds, and, while the popup is open, read the active
    /// alerts that it shows.
    fn alerts_step(&mut self, event: AlertEvent) -> Option<AlertEffect> {
        let (alerts, effect) =
            std::mem::take(&mut self.alerts).step(event, &mut self.alerts_number);
        self.alerts = alerts;
        if effect == Some(AlertEffect::Listed)
            && let (Some(place), Some(list)) = (self.place(), self.alerts.list())
        {
            let ids = list.alerts.iter().map(|a| a.id.clone()).collect();
            let shown = self
                .popup_open_at
                .map(|now| list.active(now).iter().map(|a| a.id.clone()).collect());
            self.viewed_step(viewed::Event::ListHeld {
                place: place.text,
                ids,
                shown,
            });
        }
        effect
    }

    /// Hands one event to the read alerts, and keeps the write or the
    /// removal it asks for until the applet takes it.
    fn viewed_step(&mut self, event: viewed::Event) {
        let (state, effect) = std::mem::take(&mut self.viewed).step(event);
        self.viewed = state;
        self.viewed_effects.extend(effect);
    }

    /// Where the alerts of the current place come from, by its settings:
    /// none of it with no place.
    fn alerts_from(&self) -> Option<AlertsFrom> {
        if !self.data.has_place() {
            return None;
        }
        Some(self.alerts_from_settings(&self.settings))
    }

    /// Where the alerts of the current place of `settings` come from.
    fn alerts_from_settings(&self, settings: &Settings) -> AlertsFrom {
        let with_others = settings.alerts_with_other_sources;
        let entry = places::current_entry(settings);
        let (source, area) = source_and_area(entry.as_ref());
        let index = self.providers.alerts_of(source, area, with_others);
        let from = self.providers.alert_source(source, area, with_others);
        match (index, from.unsupported, from.tooltip_line) {
            (Some(index), ..) => AlertsFrom::Provider(index),
            (None, Some(statement), Some(tooltip_line)) => AlertsFrom::NotSupported(Unsupported {
                statement,
                tooltip_line,
            }),
            _ => AlertsFrom::NoForecast,
        }
    }

    /// The alerts that count as read now.
    #[cfg(test)]
    pub fn viewed(&self) -> &Viewed {
        self.viewed.set()
    }

    /// The read alerts, and whether their file has been read.
    #[cfg(test)]
    pub fn viewed_state(&self) -> &viewed::State {
        &self.viewed
    }

    /// Takes the set read from disk at start. Only the first read counts:
    /// a later one would drop the alerts read since.
    pub fn start_viewed(&mut self, viewed: Viewed) {
        self.viewed_step(viewed::Event::ReadAtStart(viewed));
    }

    /// Takes the writes and the removal of the file of the read alerts
    /// that their changes asked for, in the order of the changes.
    pub fn take_viewed_effects(&mut self) -> Vec<viewed::Effect> {
        std::mem::take(&mut self.viewed_effects)
    }

    /// The popup has just opened, at `now`: every active alert of the
    /// current place's list is read, in the order the popup shows them.
    pub fn popup_opened(&mut self, now: Time) {
        let place = self.place().map(|place| place.text).unwrap_or_default();
        let ids = self.alerts.list().map_or(Vec::new(), |list| {
            list.active(now).iter().map(|a| a.id.clone()).collect()
        });
        self.viewed_step(viewed::Event::PopupOpened { place, ids });
    }

    /// Sets whether the popup is open while the applet handles a message:
    /// `now` is the applet's reading of the wall clock then, and none when
    /// the popup is closed or the message has been handled.
    pub fn set_popup_open_at(&mut self, now: Option<Time>) {
        self.popup_open_at = now;
    }

    /// The user opened the full statement of the alert `id`. Only an
    /// alert that is active at `now` in the list of the configured place
    /// counts; it is then read, kept with that place.
    pub fn statement_opened(&mut self, id: &str, now: Time) {
        let (Some(place), Some(list)) = (self.place(), self.alerts.list()) else {
            return;
        };
        if !list.active(now).iter().any(|alert| alert.id == id) {
            return;
        }
        self.viewed_step(viewed::Event::StatementOpened {
            id: id.to_owned(),
            place: place.text,
        });
    }

    /// The error of the last alert request, when it failed. The views read
    /// it from the view state, with the rest of the state of the alerts.
    #[cfg(test)]
    pub fn alert_error(&self) -> Option<&ProviderError> {
        self.alerts.error()
    }

    /// The settings, once they have been read.
    pub fn settings(&self) -> Option<&Settings> {
        self.data.started().then_some(&self.settings)
    }

    /// The model to show, when there is one for the configured place.
    pub fn model(&self) -> Option<&Forecast> {
        self.data.model()
    }

    /// Hands one event to the forecast data, and gives its effect.
    fn data_step(&mut self, event: DataEvent) -> Option<DataEffect> {
        let (data, effect) = std::mem::take(&mut self.data).step(event);
        self.data = data;
        effect
    }

    /// The providers that places can choose from.
    pub fn providers(&self) -> &Providers {
        &self.providers
    }

    /// What each provider did in this run, in the order of the providers.
    pub fn source_states(&self) -> &[crate::about::SourceState] {
        &self.sources
    }

    /// Sets what the provider at `index` did, for the tests of the About
    /// page, which start from a state rather than from the rounds.
    #[cfg(test)]
    pub fn set_source_state(&mut self, index: usize, state: crate::about::SourceState) {
        self.sources[index] = state;
    }

    /// The time of an answer, when a request of this run got it. The read
    /// of the disk cache at start puts the copies of an earlier run into
    /// the memory cache with that run's times. A round that finds them
    /// still fresh asks nothing, yet its model carries their time; counted
    /// as an answer, it would make the About page say that the provider
    /// answered in this run when it never did.
    fn of_this_run(&self, at: Time) -> Option<Time> {
        match self.loaded_at {
            Some(start) if at < start => None,
            _ => Some(at),
        }
    }

    /// The index of the provider of the current place, or none with no
    /// place or while the default waits for the area.
    fn current_provider(&self) -> Option<usize> {
        let entry = self.current_entry();
        let (source, area) = source_and_area(entry.as_ref());
        self.providers.of(source, area)
    }

    /// The index of the provider whose alerts the current place gets, or
    /// none with no place, with no forecast provider, or when the place
    /// gets no alerts.
    fn current_alert_provider(&self) -> Option<usize> {
        let with_others = self.settings.alerts_with_other_sources;
        let entry = self.current_entry();
        let (source, area) = source_and_area(entry.as_ref());
        self.providers.alerts_of(source, area, with_others)
    }

    /// Where the alerts of the current place come from, for the popup: the
    /// provider that gives them, and the statement of a place without
    /// alerts, which comes from the state of the alerts alone, so that the
    /// panel and the popup cannot decide it apart.
    pub fn alert_source(&self) -> crate::provider::AlertSource {
        let provider = match self.alerts_from() {
            Some(AlertsFrom::Provider(index)) => Some(self.providers.all()[index].identity()),
            _ => None,
        };
        let unsupported = self.alerts.unsupported();
        crate::provider::AlertSource {
            provider,
            unsupported: unsupported.map(|u| u.statement.clone()),
            tooltip_line: unsupported.map(|u| u.tooltip_line.clone()),
        }
    }

    /// Tells the state of the alerts where the alerts of the current place
    /// come from after a change of the settings, against `before`, where
    /// they came from by the settings the state last heard. This is the
    /// one place that works it out from the settings after a change, so
    /// that the statement the panel shows, which the state holds, and the
    /// provider that the popup names, which the settings give, cannot
    /// drift apart.
    ///
    /// A new alert provider for the same place drops the alerts, their
    /// error and its wait, which belonged to the old provider, and the
    /// alert request in flight is abandoned, so that its answer is written
    /// nowhere; the effect then says whether the switch gave the place
    /// alerts to ask at once.
    fn alerts_after(
        &mut self,
        before: Option<&AlertsFrom>,
        change: SettingsChange,
    ) -> Option<AlertEffect> {
        let event = match (self.alerts_from(), change) {
            (None, SettingsChange::Area) => return None,
            (None, _) => AlertEvent::NoPlace,
            (Some(to), SettingsChange::NewPlace) => AlertEvent::PlaceChanged(to),
            (Some(to), _) if Some(&to) == before => AlertEvent::SettingsSame,
            (Some(to), change) => {
                // The place and its forecast provider stayed, and a place
                // that has a forecast provider cannot lose it this way, so
                // the state never hears a change to a place with no
                // forecast provider.
                debug_assert!(
                    !matches!(to, AlertsFrom::NoForecast),
                    "the alert provider changed to a place with no forecast provider"
                );
                let switch = change == SettingsChange::Read;
                AlertEvent::ProviderChanged { to, switch }
            }
        };
        let effect = self.alerts_step(event);
        if let Some(AlertEffect::ProviderChanged { .. }) = effect {
            let effects = self
                .slot
                .step(SlotEvent::AlertProviderChanged, &mut self.last_job);
            debug_assert!(effects.is_empty());
        }
        effect
    }

    /// The entry of the current place in the list, as the settings hold it.
    fn current_entry(&self) -> Option<PlaceEntry> {
        self.settings().and_then(places::current_entry)
    }

    /// Takes the changes of the list of places that area answers made,
    /// for the applet to write in the order they were made.
    pub fn take_writes(&mut self) -> Vec<PlacesWrite> {
        std::mem::take(&mut self.areas.writes)
    }

    /// The cache files of every provider with the kinds each keeps, which
    /// a restore of the defaults removes.
    pub fn removals(&self) -> Vec<(DiskCache, &'static [&'static str])> {
        self.providers
            .all()
            .iter()
            .zip(&self.disks)
            .filter_map(|(p, d)| d.clone().map(|d| (d, p.kinds())))
            .collect()
    }

    /// The error of the last round, when it failed. The view reads it from
    /// the forecast data; tests read it here.
    #[cfg(test)]
    pub fn error(&self) -> Option<&ProviderError> {
        self.data.error()
    }

    /// The configured place, when the settings have been read and hold a
    /// usable one. It is read from the settings each time, so that it can
    /// never differ from them.
    pub fn place(&self) -> Option<Place> {
        if self.data.has_place() {
            self.settings.place()
        } else {
            None
        }
    }

    /// Whether no job is running: a job holds the memory cache while it
    /// runs. Tests use it to see that an action started no round.
    #[cfg(test)]
    pub fn idle(&self) -> bool {
        self.slot.is_idle()
    }

    /// The number of the job that runs, while one does.
    #[cfg(test)]
    pub fn running_job(&self) -> Option<u64> {
        self.slot.number()
    }

    /// The answer that the memory cache holds for `url`, while no job has
    /// the cache. Tests use it to see what a round kept or dropped.
    #[cfg(test)]
    pub fn kept(&self, url: &str) -> Option<&crate::cache::Cached> {
        self.slot.cache()?.get(url)
    }

    /// What the system gives the settings that follow it. A new value
    /// changes only what is shown, so it starts no round.
    pub fn set_system(&mut self, system: System) {
        self.system = system;
    }

    pub fn system(&self) -> &System {
        &self.system
    }

    /// The unit to show temperatures in.
    pub fn unit(&self) -> Unit {
        self.settings.unit.applied(&self.system)
    }

    /// The clock that times are written on.
    pub fn clock(&self) -> Clock {
        self.settings.clock.applied(&self.system)
    }

    /// The mark that snow amounts are written with.
    pub fn decimal_mark(&self) -> DecimalMark {
        self.settings.decimal_mark.applied(&self.system)
    }

    /// What the panel shows, from memory only. The refresh does not know
    /// the system's zone, which the applet holds; it gives no zone, and the
    /// applet sets it.
    pub fn view_state(&self) -> view::State<'_> {
        view::State {
            data: self.data.as_ref(),
            unit: self.unit(),
            refresh_minutes: self.settings.refresh_minutes,
            alerts: self.alerts.as_ref(),
            place: self.settings().and_then(Settings::coordinates),
            viewed: Some(self.viewed.set()),
            alert_mark: self.settings.alert_mark,
            alert_icon: self.settings.alert_icon,
            clock: self.clock(),
            system_zone: None,
        }
    }

    /// The boot time at which the next round is due, so that the applet
    /// can wake then.
    pub fn due(&self, now: Clocks) -> Option<Duration> {
        // While the forecast waits, a round of the alerts alone may come
        // first.
        let alerts = self.pause.due(
            &self.schedule,
            now.boot,
            self.alerts_from_another_provider(),
        );
        match (self.schedule.due(), alerts) {
            (Some(round), Some(alerts)) => Some(round.min(alerts)),
            (round, alerts) => round.or(alerts),
        }
    }

    #[cfg(test)]
    pub fn failures(&self) -> u32 {
        self.schedule.failures()
    }

    #[cfg(test)]
    pub fn schedule(&self) -> &Schedule {
        &self.schedule
    }

    #[cfg(test)]
    pub fn pause(&self) -> Pause {
        self.pause
    }

    /// New settings have been read. The first reading starts the applet:
    /// with a place, the disk cache is read before any request. Later, a
    /// new place drops the model and the answers of the old one and is
    /// asked at once, and a new interval applies from the next wait. A new
    /// unit only changes what the view shows.
    pub fn settings_changed(&mut self, settings: Settings, now: Clocks) -> Option<Job> {
        self.read_settings(settings, false, now)
    }

    /// Takes `settings` as read, or as restored to the defaults when
    /// `restore` is set, and does what the forecast data says the change
    /// needs.
    fn read_settings(&mut self, settings: Settings, restore: bool, now: Clocks) -> Option<Job> {
        let started = self.data.started();
        let old_place = self.place();
        let old_provider = self.current_provider();
        let old_entry = self.current_entry();
        let old_alerts = self.alerts_from();
        let old_minutes = self.settings().map(|s| s.refresh_minutes);
        let old_use = self.forecast_use();
        let old_list = places::my_places(&self.settings);
        // The defaults of a restore hold no place, so they drop every
        // answer still held.
        self.settings = self.areas.applied_to(settings);
        self.end_forecast_use(&old_use);
        if started && !restore {
            self.outside_read(&old_list, now);
        }
        if old_minutes != Some(self.settings.refresh_minutes) {
            self.schedule
                .step(now, Event::IntervalChanged(self.settings.refresh_minutes));
        }
        let place = self.settings.place();
        let event = if restore {
            DataEvent::Restore
        } else {
            // A new source of the current place that gives it another
            // provider is a new place for the refresh: nothing of the old
            // provider's answers may make the model of the new one. The
            // provider is read only once the settings count as read, since
            // before that no provider was ever asked.
            let same_text = place.as_ref().map(|p| &p.text) == old_place.as_ref().map(|p| &p.text);
            let same_provider = self.current_provider() == old_provider;
            if started && same_text {
                self.check_chosen_source(old_entry.as_ref(), same_provider);
            }
            DataEvent::SettingsRead {
                place: place.is_some(),
                same: started && same_text && same_provider,
            }
        };
        let effect = self.data_step(event);
        // No place, a restore and a change of place are one reset of the
        // alerts, which raises their number before any job of the new
        // place starts, the read of the cache files among them.
        let change = match effect {
            Some(DataEffect::ReadFiles | DataEffect::PlaceChanged) => SettingsChange::NewPlace,
            _ => SettingsChange::Read,
        };
        let alerts = self.alerts_after(old_alerts.as_ref(), change);
        match effect {
            Some(DataEffect::ReadFiles) => {
                let effects = self.slot.step(SlotEvent::FirstSettings, &mut self.last_job);
                return self.apply(effects, place, now);
            }
            Some(DataEffect::PlaceChanged) => self.start_over(true, now),
            Some(DataEffect::NoPlace | DataEffect::Restore) => self.start_over(false, now),
            // The first reading with no place, or a restore before any
            // reading, starts nothing: no file is read and no request made.
            None if !started => return None,
            None if self.alerts_from() != old_alerts => {
                // Only the switch for the alerts of another provider
                // changes the alert provider of the same place and
                // forecast provider. A switch that gives the place alerts
                // asks them at once rather than at the next interval; the
                // forecast of that round comes from the cache while it is
                // fresh.
                let event = if alerts == Some(AlertEffect::ProviderChanged { ask: true }) {
                    self.schedule.step(now, Event::Asked);
                    PauseEvent::AlertsGiven
                } else {
                    PauseEvent::AlertProviderChanged
                };
                self.pause_step(now, event);
            }
            None => {}
        }
        self.poll(now)
    }

    /// The current place, or its provider, changed, and the forecast data
    /// has dropped the model and the error: the alerts, their waits and the
    /// plan of the rounds of the alerts alone belonged to the old one too,
    /// the job that runs and the area checks are abandoned, and the new
    /// place, when `place` says there is one, is asked at once.
    fn start_over(&mut self, place: bool, now: Clocks) {
        self.pause_step(now, PauseEvent::PlaceChanged);
        let effects = self
            .slot
            .step(SlotEvent::PlaceChanged { place }, &mut self.last_job);
        self.apply(effects, None, now);
    }

    /// Carries out the effects of a step of the slot of the job in flight,
    /// and gives the job it starts. A job starts only for `place`, which is
    /// none only where no job can start.
    fn apply(
        &mut self,
        effects: Vec<SlotEffect>,
        place: Option<Place>,
        now: Clocks,
    ) -> Option<Job> {
        let mut started = None;
        for effect in effects {
            match effect {
                SlotEffect::Start(start) => {
                    // The callers that give no place hand over only effects
                    // that start nothing. A start without a place would make
                    // no job, and the slot would wait for the end of a job
                    // that no thread runs.
                    debug_assert!(place.is_some(), "a job started with no place");
                    started = place.clone().map(|place| self.job(start, place, now));
                }
                // A step whose effect is a round to start is only the poll,
                // which reads the schedule itself; the effect of every other
                // event, the abandon of a round whose job the slot already
                // abandoned, asks nothing more here.
                SlotEffect::Schedule(event) => {
                    self.schedule.step(now, event);
                }
                SlotEffect::AbandonChecks => {
                    self.check_step(now, CheckEvent::RoundStarted);
                }
                // The alerts of the old place went with the reset of their
                // state, which the change of place made before this step.
                SlotEffect::StartOver => {
                    self.check_step(now, CheckEvent::PlaceChanged);
                }
            }
        }
        started
    }

    /// Hands one event to the area checks, and gives the check it starts.
    fn check_step(&mut self, now: Clocks, event: CheckEvent) -> Option<Job> {
        match self.checks.step(now.boot, event, &mut self.last_job)? {
            CheckEffect::Start(check) => self.check_job(check),
            CheckEffect::Keep(_) => None,
        }
    }

    /// Hands one event to the plan of the rounds of the alerts alone.
    fn pause_step(&mut self, now: Clocks, event: PauseEvent) -> Option<PauseEffect> {
        let (pause, effect) = self.pause.step(&self.schedule, now.boot, event);
        self.pause = pause;
        effect
    }

    /// Whether the alerts of the current place come from another provider
    /// than its forecast, one that has alerts: then a pause that the
    /// forecast's service asked for does not hold the alerts back.
    fn alerts_from_another_provider(&self) -> bool {
        self.alert_provider_with_alerts()
            .is_some_and(|index| Some(index) != self.current_provider())
    }

    /// The alert provider of the current place, when that provider has an
    /// alert request to make.
    fn alert_provider_with_alerts(&self) -> Option<usize> {
        self.current_alert_provider()
            .filter(|&index| self.providers.all()[index].alerts().is_some())
    }

    /// Applies an answer of the area of the place with place text `text`.
    /// An answer that changes the area of an entry changes the list, which
    /// the applet then writes. Gives whether the current place now has
    /// another provider than before; a place that had none and gets one
    /// does not count, since its round goes on with that provider.
    fn answer_area(&mut self, text: &str, area: Area, now: Clocks) -> bool {
        let alerts_before = self.alerts_from();
        self.answer_area_after(text, area, alerts_before, now)
    }

    /// A reading of the settings that changed the area of a listed place
    /// to outside carries an answer that another writer got, so that place
    /// asks again a day after the reading. The first reading of the run is
    /// no answer: its places held outside ask once after the start.
    fn outside_read(&mut self, old_list: &[PlaceEntry], now: Clocks) {
        for entry in places::my_places(&self.settings) {
            let Some(text) = entry.place().map(|p| p.text) else {
                continue;
            };
            let was = old_list
                .iter()
                .find(|old| old.place().is_some_and(|p| p.text == text));
            if entry.area == Area::Outside && was.is_some_and(|old| old.area != Area::Outside) {
                self.outside.learned(&text, now.boot);
            }
        }
    }

    /// Where the alerts of the current place would come from once the
    /// area `area` of the place `text` is applied, when that differs from
    /// where they come from now.
    fn alerts_with_area(&self, text: &str, area: Area) -> Option<AlertsFrom> {
        let settings = self.settings()?;
        let (write, _) = places::answer_area(settings, text, area)?;
        let to = self.alerts_from_settings(&write.applied_to(settings));
        (self.alerts_from().as_ref() != Some(&to)).then_some(to)
    }

    /// Applies an answer of the area as `answer_area` does, with the
    /// state of the alerts already at `alerts_before`: the read of the
    /// cache files hands its area to that state itself.
    fn answer_area_after(
        &mut self,
        text: &str,
        area: Area,
        alerts_before: Option<AlertsFrom>,
        now: Clocks,
    ) -> bool {
        // An answer outside counts the day again whether or not it changes
        // the entry: one that keeps the area writes nothing below.
        if area == Area::Outside {
            self.outside.learned(text, now.boot);
        }
        let Some(settings) = self.settings().cloned() else {
            return false;
        };
        let Some((write, effects)) = places::answer_area(&settings, text, area) else {
            return false;
        };
        let old_use = self.forecast_use();
        let source_before = self.alerts_from();
        self.settings = write.applied_to(&settings);
        self.end_forecast_use(&old_use);
        self.areas.answered(text, area, write);
        // An area that changes only where the alerts come from starts no
        // round: the answer came in a round, which asks the alerts of the
        // new alert provider itself. The whole source of the alerts is
        // compared, not only which provider gives them: a place that gets
        // its first forecast provider, one without alerts, and a place
        // whose statement now names the switch for US alerts both keep
        // no alert provider, yet must show the new statement. The read of
        // the cache files hands over the source its state already holds,
        // so the check below compares with the settings before the write.
        if !effects.provider_changed {
            // With one provider for every place no statement is shown, which
            // the step cannot know, so nothing is compared.
            debug_assert!(
                self.providers.area_checker().is_none()
                    || effects.alert_provider_changed == (self.alerts_from() != source_before),
                "the refresh and the step disagree on the alert source of {text}"
            );
            self.alerts_after(alerts_before.as_ref(), SettingsChange::Area);
        }
        effects.provider_changed
    }

    /// Whether each provider, in their order, is the forecast provider of
    /// at least one place of the list as the settings page shows it.
    fn forecast_use(&self) -> Vec<bool> {
        let mut used = vec![false; self.sources.len()];
        for entry in places::my_places(&self.settings) {
            let index = self.providers.of(entry.source.as_deref(), entry.area);
            if let Some(slot) = index.and_then(|index| used.get_mut(index)) {
                *slot = true;
            }
        }
        used
    }

    /// A provider that was the forecast provider of a place, by `before`,
    /// and now is that of none drops the result of its last forecast
    /// round. Its About row would otherwise show the error of a round that
    /// it no longer makes while it still gives a place its alerts.
    fn end_forecast_use(&mut self, before: &[bool]) {
        let after = self.forecast_use();
        for index in 0..self.sources.len() {
            if before.get(index) == Some(&true) && after.get(index) == Some(&false) {
                self.source_step(Some(index), RunEvent::ForecastUseEnded);
            }
        }
    }

    /// Moves the About state of the provider at `index` on by `event`;
    /// nothing with no provider.
    fn source_step(&mut self, index: Option<usize>, event: RunEvent) {
        if let Some(state) = index.and_then(|index| self.sources.get_mut(index)) {
            *state = std::mem::take(state).step(event);
        }
    }

    /// The current place kept its place text through new settings, and
    /// `same_provider` says whether the refresh found that it kept its
    /// provider. When the source of the place was chosen, the step of that
    /// choice decided the same, and a debug build stops where the two
    /// differ. With one provider for every place no source changes the
    /// provider, which the step cannot know, so nothing is compared.
    fn check_chosen_source(&self, before: Option<&PlaceEntry>, same_provider: bool) {
        if !cfg!(debug_assertions) || self.providers.area_checker().is_none() {
            return;
        }
        let (Some(before), Some(after)) = (before, self.current_entry()) else {
            return;
        };
        let with_others = self.settings.alerts_with_other_sources;
        if let Some(effects) = places::chosen_effects(before, &after, with_others) {
            debug_assert_eq!(
                !same_provider, effects.provider_changed,
                "the refresh and the step disagree on the provider of {:?}",
                after.name
            );
        }
    }

    /// An error of the service that answers the area, of an area check or
    /// of a forecast round of the current place, whose answer asks for a
    /// wait in its `Retry-After` holds back every area check until the
    /// wait ends, at most a day. A change of place ends the hold.
    ///
    /// Only that service error counts: a place that the service does not
    /// cover also carries a wait, but it is how long that answer holds for
    /// that one place, not a pause of the service, and it must not stop
    /// the checks of the other places for a day.
    fn area_failed(&mut self, error: &ProviderError, now: Clocks) {
        if let Some(seconds) = service_wait(error) {
            self.check_step(now, CheckEvent::AreaServiceWait(seconds));
        }
    }

    /// The place texts of the other places of the list whose area may be
    /// asked at `now`, in order: their area is not known, or they are held
    /// outside and their day has passed, and the providers tell places
    /// apart by it. The current place is asked by its own rounds.
    fn area_asks(&self, now: Clocks) -> Vec<String> {
        let Some(settings) = self.settings() else {
            return Vec::new();
        };
        if !self.providers.checks_area() {
            return Vec::new();
        }
        let current = self.place().map(|p| p.text);
        let current = current.as_ref();
        places::area_asks_when(settings, |text| self.outside.due(text, now.boot))
            .into_iter()
            .filter(|text| Some(text) != current && self.place_of(text).is_some())
            .collect()
    }

    /// The place of the entry of the list with place text `text`.
    fn place_of(&self, text: &str) -> Option<Place> {
        let settings = self.settings()?;
        places::my_places(settings)
            .into_iter()
            .find_map(|e| e.place().filter(|p| p.text == text))
    }

    /// No job runs after the end or the loss of the job in the slot, or of
    /// a check: the area checks may go on, one place at a time.
    fn slot_freed(&mut self, now: Clocks, after_check: bool) -> Option<Job> {
        if !self.slot.is_idle() {
            return None;
        }
        let asks = self.area_asks(now);
        let event = if after_check {
            CheckEvent::FreedAfterCheck { asks }
        } else {
            CheckEvent::FreedAfterJob { asks }
        };
        self.check_step(now, event)
    }

    /// The job of a check of another place's area, with an empty memory
    /// cache of its own: it holds none of the refresh's, so a round that
    /// comes due never waits for it.
    fn check_job(&self, check: jobs::Check) -> Option<Job> {
        Some(Job {
            work: Work::Check,
            providers: self.providers.clone(),
            disks: Vec::new(),
            provider: None,
            alert_provider: None,
            state: None,
            ask_area: false,
            place: self.place_of(&check.place)?,
            cache: MemoryCache::new(),
            id: check.number,
            alerts_number: self.alerts_number,
            abandoned: check.abandon,
        })
    }

    /// Every setting went back to its default, which sets no place: the
    /// change applies as a change of the settings, and then the memory
    /// cache, the alert list and the set of read alerts are emptied, as on
    /// a new install. It starts no job, since the defaults have no place;
    /// the removal of the file of the read alerts waits with their effects.
    pub fn restore(&mut self, defaults: Settings, now: Clocks) {
        // A round runs only for a place, and the defaults have none, so the
        // change of place abandons any round that still runs: its answers
        // never reach the emptied cache.
        let job = self.read_settings(defaults, true, now);
        debug_assert!(job.is_none(), "the defaults started a job");
        let effects = self.slot.step(SlotEvent::Restore, &mut self.last_job);
        debug_assert!(effects.is_empty());
        self.check_step(now, CheckEvent::PlaceChanged);
        self.viewed_step(viewed::Event::Restore);
    }

    /// The clocks are read once each `schedule::TICK`: a suspend since the
    /// last tick starts a round, and a round that came due while the system
    /// slept starts.
    pub fn tick(&mut self, now: Clocks) -> Option<Job> {
        self.schedule.step(now, Event::Tick);
        self.poll(now)
    }

    /// Starts a round when one is due and no job holds the cache: a round
    /// of the schedule, or else a round that asks the alerts alone.
    pub fn poll(&mut self, now: Clocks) -> Option<Job> {
        let place = self.place()?;
        // Only an idle slot asks the schedule: while a job runs, its end or
        // its loss polls again.
        let idle = self.slot.is_idle();
        let round_runs = self.schedule.running_since().is_some();
        let started = idle && self.schedule.step(now, Event::Poll) == Some(Effect::Start);
        // The plan of the alerts alone hears every poll, also one in which
        // a job holds the cache, so that a round it must skip moves on to
        // the next interval rather than staying due in the past. A round of
        // the schedule starts only once the forecast's wait is over, which
        // ends the pause.
        let facts = PollFacts {
            from_another_provider: self.alerts_from_another_provider(),
            cache_held: started || !idle,
            alert_wait_runs: self.alerts.wait().is_some_and(|until| now.boot < until),
            round_runs,
        };
        let alerts_alone = self.pause_step(now, PauseEvent::Poll(facts));
        let due = if started {
            if self.current_provider().is_none() && !self.may_ask_area(now) {
                // The default waits for an area that no check may ask yet:
                // the round can ask nothing, and waits as long as the
                // checks do. The wait is rounded up to whole seconds: a
                // wait cut down to the second would make the next round
                // come due just before the hold ends, ask nothing again and
                // count one more failed round.
                let hold = self.checks.hold_left(now.boot);
                let left = hold.as_secs() + u64::from(hold.subsec_nanos() > 0);
                Due::RoundAsksNothing {
                    wait_seconds: i64::try_from(left).unwrap_or(i64::MAX),
                }
            } else {
                Due::Round
            }
        } else if alerts_alone.is_some() {
            Due::AlertsAlone
        } else {
            Due::Nothing
        };
        let effects = self.slot.step(SlotEvent::Poll(due), &mut self.last_job);
        self.apply(effects, Some(place), now)
    }

    /// Whether the round of the current place asks its area first: the
    /// area is not known, or the place is held outside and its day has
    /// passed; the providers tell places apart by it, and no wait holds the
    /// checks back.
    fn may_ask_area(&self, now: Clocks) -> bool {
        let asks = |e: &PlaceEntry| match e.area {
            Area::Unknown => true,
            Area::Outside => e
                .place()
                .is_some_and(|p| self.outside.due(&p.text, now.boot)),
            Area::Inside => false,
        };
        self.providers.checks_area()
            && self.current_entry().is_some_and(|e| asks(&e))
            && !self.checks.holds(now.boot)
    }

    /// The job that the slot started, for `place`.
    fn job(&self, start: Start, place: Place, now: Clocks) -> Job {
        let work = match start.kind {
            Kind::Load => Work::Load,
            Kind::Forecast => Work::Round,
            Kind::Alerts | Kind::AlertsAlone => Work::Alerts,
        };
        Job {
            work,
            providers: self.providers.clone(),
            disks: self.disks.clone(),
            provider: self.current_provider(),
            alert_provider: self.current_alert_provider(),
            state: self.current_entry().map(|e| places::state_of(&e)),
            ask_area: work == Work::Round && self.may_ask_area(now),
            place,
            cache: start.cache,
            id: start.number,
            alerts_number: self.alerts_number,
            abandoned: start.abandon,
        }
    }

    /// Job or check `id` ended without giving a result back. The refresh
    /// goes on with an empty cache, and the schedule hears what the lost
    /// job's kind says, so that the rounds never stop for good. With no job
    /// after it, the area checks go on.
    pub fn lost(&mut self, id: u64, now: Clocks) -> Option<Job> {
        if self.checks.running() == Some(id) {
            self.check_step(now, CheckEvent::Lost(id));
            return self.poll(now).or_else(|| self.slot_freed(now, true));
        }
        // A job that is no longer in the slot was abandoned, and its loss
        // changes nothing.
        let counts = self.slot.kind_of(id).is_some();
        let effects = self.slot.step(SlotEvent::Lost(id), &mut self.last_job);
        self.apply(effects, None, now);
        let job = self.poll(now);
        if !counts || job.is_some() {
            return job;
        }
        self.slot_freed(now, false)
    }

    /// A job ended. Only its number decides whether it counts: every change
    /// of place takes the job out of the slot, so a job still there is one
    /// of the current place. A failed round leaves the model of an earlier
    /// round in place, so that the panel shows the last data with its age.
    pub fn finished(&mut self, done: Done, now: Clocks) -> Option<Job> {
        if let Given::Check(answer) = &done.given {
            return self.check_ended(done.id, answer.clone(), now);
        }
        // The end of an abandoned job is no round at all: it changes
        // neither the cache, the model nor the schedule.
        let Some(kind) = self.slot.kind_of(done.id) else {
            return self.poll(now);
        };
        let round = match (kind, done.given) {
            (
                Kind::Load,
                Given::Load {
                    model,
                    alerts,
                    area,
                },
            ) => {
                self.loaded_at.get_or_insert(done.ran_at);
                self.load_ended(
                    &done.place.text,
                    done.alerts_number,
                    model,
                    alerts,
                    area,
                    now,
                );
                None
            }
            (
                Kind::Forecast,
                Given::Round {
                    area,
                    forecast,
                    used,
                },
            ) => Some(self.forecast_ended(&done.place.text, area, forecast, used, now)),
            // A round of the alerts alone has no forecast, and so no result
            // for the schedule: only the alert request of a round of the
            // schedule ends that round.
            (Kind::Alerts | Kind::AlertsAlone, Given::Alerts(result)) => {
                // The alert provider changed while the job ran when its
                // number is no longer the current one: an answer of a
                // provider that the place no longer has says nothing of
                // the alerts it has now, nor of that provider's state.
                if done.alerts_number == self.alerts_number {
                    let asked = self.current_alert_provider();
                    let event = match &result {
                        Ok(list) => RunEvent::AlertsAnswered(self.of_this_run(list.fetched_at)),
                        Err(error) => RunEvent::AlertsFailed(error.clone()),
                    };
                    self.source_step(asked, event);
                }
                self.alerts_ended(done.alerts_number, result, now);
                None
            }
            // A job gives the result of its own kind; any other is taken as
            // its loss, so that the rounds go on.
            _ => return self.lost(done.id, now),
        };
        let event = SlotEvent::Done {
            number: done.id,
            cache: done.cache,
            round,
        };
        let effects = self.slot.step(event, &mut self.last_job);
        if round == Some(RoundEnd::NewProvider) {
            // The new provider's round starts at the next poll, as for a
            // change of place, and no other place is asked before it.
            self.apply(effects, None, now);
            return self.poll(now);
        }
        if let Some(alerts) = self.apply(effects, Some(done.place), now) {
            return Some(alerts);
        }
        // A round queued while this one ran starts now; only with none do
        // the areas of the other places get asked, one at a time.
        self.poll(now).or_else(|| self.slot_freed(now, false))
    }

    /// The read of the cache files at start ended for the place `text`:
    /// its model and alert list are applied, and an area that a point file
    /// gave a place with no provider gives it one.
    fn load_ended(
        &mut self,
        text: &str,
        number: u64,
        model: Option<Forecast>,
        alerts: Option<AlertList>,
        area: Option<Area>,
        now: Clocks,
    ) {
        // The list of the files passes the check of the number before the
        // area that the read found is applied: applied first, the area
        // would change the alert provider, raise the number, and drop the
        // list that the read made for that very provider.
        let current = number == self.alerts_number;
        let gives = area.and_then(|area| self.alerts_with_area(text, area));
        // Below, the refresh takes it that the state applied the area
        // whenever the number was current. The state applies it only while
        // the place has no alert provider, which holds because the read
        // finds an area only for a place with no forecast provider. A load
        // that finds one for another place would change the alert provider
        // with no new number and no reset.
        debug_assert!(
            gives.is_none() || !current || self.alerts == PlaceAlerts::NoAlertProvider,
            "a load found an area in {:?}",
            self.alerts
        );
        self.alerts_step(AlertEvent::LoadDone {
            number,
            list: alerts,
            area: gives.clone(),
        });
        if let Some(area) = area {
            // A place that had no provider gets one: that is no change of
            // provider, so nothing starts over. The state of the alerts
            // heard the area with the read.
            let before = gives.filter(|_| current).or_else(|| self.alerts_from());
            self.answer_area_after(text, area, before, now);
        }
        let effect = self.data_step(DataEvent::LoadDone(model));
        debug_assert!(effect.is_none());
    }

    /// The forecast requests of a round for the place `text` ended. Gives
    /// how the round goes on: with another provider when an answer of the
    /// area gave the place one, else with or without its alert request.
    fn forecast_ended(
        &mut self,
        text: &str,
        area: Option<Result<Area, ProviderError>>,
        forecast: Option<Result<Forecast, ProviderError>>,
        used: Option<usize>,
        now: Clocks,
    ) -> RoundEnd {
        let changed = match &area {
            Some(Ok(known)) => self.answer_area(text, *known, now),
            Some(Err(error)) => {
                self.area_failed(error, now);
                false
            }
            None => false,
        };
        // The point request of a round of the provider that decides the
        // area answers the area as a check does: a place it does not cover
        // takes the other provider, and the error never reaches the view.
        let answered = match (&forecast, used) {
            (Some(Err(ProviderError::NotCovered { .. })), Some(index))
                if self.providers.answers_area(index) =>
            {
                self.answer_area(text, Area::Outside, now)
            }
            (Some(Ok(_)), Some(index)) if self.providers.answers_area(index) => {
                self.answer_area(text, Area::Inside, now)
            }
            _ => false,
        };
        if changed || answered {
            // The slot hears the end of this round as a change of place, so
            // the forecast data's effect asks nothing more here.
            let effect = self.data_step(DataEvent::ProviderChanged);
            debug_assert_eq!(effect, Some(DataEffect::PlaceChanged));
            self.alerts_after(None, SettingsChange::NewPlace);
            self.pause_step(now, PauseEvent::PlaceChanged);
            return RoundEnd::NewProvider;
        }
        // The provider that the round asked: the forecast's, or the one
        // whose point request failed before any forecast was asked, which
        // fails the round as its own.
        let asked = match (&forecast, &area) {
            (Some(_), _) => used,
            (None, Some(Err(_))) => self.providers.area_checker(),
            _ => None,
        };
        let result = match (forecast, area) {
            (Some(result), _) => Some(result),
            (None, Some(Err(error))) => Some(Err(error)),
            // No forecast was asked and no area request failed: the round
            // asked nothing that the view could show. As with a round that
            // can ask nothing, the model and the error stay as they were.
            (None, _) => None,
        };
        // The forecast is applied now, before the alert request, and the
        // view shows it while that request runs.
        let event = match &result {
            Some(Ok(model)) => Some(RunEvent::RoundAnswered(
                self.of_this_run(model.fetched_at()),
            )),
            Some(Err(error)) => Some(RunEvent::RoundFailed(error.clone())),
            None => None,
        };
        if let Some(event) = event {
            self.source_step(asked, event);
        }
        let outcome = match result {
            // It still counts as one failed round, so that the schedule
            // does not ask again at once; no service asked for a wait.
            None => Outcome::Failure { wait_seconds: None },
            Some(Ok(model)) => {
                let effect = self.data_step(DataEvent::Succeeded(model));
                debug_assert!(effect.is_none());
                Outcome::Success
            }
            Some(Err(error)) => {
                let wait_seconds = error.wait_seconds();
                crate::log(&format!("round failed: {}", error.log_text()));
                // Every area check is a point request to the service that
                // answers the area, so a pause that this service asks for
                // in its own round holds the checks of the other places
                // back too. A pause of another provider says nothing of
                // this service.
                if asked.is_some_and(|index| self.providers.answers_area(index)) {
                    self.area_failed(&error, now);
                }
                let effect = self.data_step(DataEvent::Failed(error));
                debug_assert!(effect.is_none());
                Outcome::Failure { wait_seconds }
            }
        };
        // An error that asks for a wait means that the service asked for a
        // pause, or does not cover the place: its alerts are not asked
        // either. Alerts from another provider are, since that service
        // asked for nothing, and during the wait they are asked alone once
        // an interval.
        let with_wait = matches!(
            outcome,
            Outcome::Failure {
                wait_seconds: Some(_)
            }
        );
        let started = self.schedule.running_since().unwrap_or(now.boot);
        // The schedule keeps the forecast's outcome and starts its wait
        // now; the round ends as the forecast did once the alert request
        // that follows it ends too.
        self.schedule.step(now, Event::ForecastEnded(outcome));
        self.pause_step(now, PauseEvent::ForecastEnded { started, with_wait });
        let paused = with_wait && self.current_alert_provider() == used;
        if !paused && self.alerts_may_be_asked(now) {
            RoundEnd::AlertsAsked
        } else {
            RoundEnd::Ended
        }
    }

    /// The check of another place's area ended. An answer of a check that
    /// was abandoned is dropped; one that says the area is kept with the
    /// place; a failure writes nothing, and its wait holds back every
    /// check. Then the next place is asked, unless a round is due.
    fn check_ended(
        &mut self,
        id: u64,
        answer: Result<Area, ProviderError>,
        now: Clocks,
    ) -> Option<Job> {
        let counts = self.checks.running() == Some(id);
        let event = match &answer {
            Ok(_) => CheckEvent::Answered(id),
            Err(error) => CheckEvent::Failed {
                number: id,
                wait_seconds: service_wait(error),
            },
        };
        let effect = self.checks.step(now.boot, event, &mut self.last_job);
        if !counts {
            return self.poll(now);
        }
        match answer {
            // The current place is never checked this way, so its provider
            // stays as it is.
            Ok(area) => {
                if let Some(CheckEffect::Keep(text)) = effect {
                    self.answer_area(&text, area, now);
                }
            }
            // The place stays to be asked after the next round.
            Err(error) => crate::log(&format!("area check failed: {}", error.log_text())),
        }
        self.poll(now).or_else(|| self.slot_freed(now, true))
    }

    /// Whether the round that just asked for the forecast may also ask for
    /// the alerts: the place has an alert provider, and no wait of an
    /// alert error runs. A fresh alert answer needs no request; the
    /// provider then gives its list again from the cache.
    fn alerts_may_be_asked(&self, now: Clocks) -> bool {
        self.alert_provider_with_alerts().is_some()
            && self.alerts.wait().is_none_or(|until| now.boot >= until)
    }

    /// The alert request of the configured place ended. A list that reads
    /// replaces the one before it whole and ends the alert error; an error
    /// leaves the list as it was, and the wait it asks for holds back the
    /// alert requests alone, at most a day. An error of a request made for
    /// an earlier place or alert provider is dropped by the step, and so
    /// writes no line either: the log would report a failure that the
    /// applet ignored.
    fn alerts_ended(&mut self, number: u64, result: Result<AlertList, ProviderError>, now: Clocks) {
        let event = match result {
            Ok(list) => AlertEvent::Answer { number, list },
            Err(error) => {
                if number == self.alerts_number {
                    crate::log(&format!("alerts failed: {}", error.log_text()));
                }
                let wait = error
                    .wait_seconds()
                    .map(|seconds| now.boot + error_wait(seconds));
                AlertEvent::Error {
                    number,
                    error,
                    wait,
                }
            }
        };
        self.alerts_step(event);
    }
}

/// The wait of a service error with `Retry-After`: the only error of the
/// area's service that holds every area check back. A place that the
/// service does not cover also carries a wait, but it is how long that
/// answer holds for that one place, not a pause of the service.
fn service_wait(error: &ProviderError) -> Option<i64> {
    match error {
        ProviderError::Service {
            wait_seconds: Some(seconds),
            ..
        } => Some(*seconds),
        _ => None,
    }
}

/// The chosen source and the known area of the current place's entry, as
/// the providers take them. With no entry the providers hear what they
/// hear of a place at its default whose area is not known, so that the
/// forecast provider, the alert provider and the statement of the alerts
/// all treat a missing entry the same way.
fn source_and_area(entry: Option<&PlaceEntry>) -> (Option<&str>, Area) {
    entry.map_or((None, Area::Unknown), |e| (e.source.as_deref(), e.area))
}

// The tests of the source and the area of each place see the jobs that
// the refresh hands out, so they sit inside it.
#[cfg(test)]
#[path = "source_tests.rs"]
mod source_tests;

// The tests of what each provider keeps for the About page hand the
// refresh the results of its own jobs, so they sit inside it too.
#[cfg(test)]
#[path = "about_state_tests.rs"]
mod about_state_tests;

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::time::Duration;

    /// A reading with no suspend so far: both clocks at `seconds`.
    pub fn at(seconds: u64) -> Clocks {
        Clocks {
            boot: Duration::from_secs(seconds),
            monotonic: Duration::from_secs(seconds),
        }
    }

    /// A reading at boot time `boot` after the system slept `slept` seconds
    /// in all: the monotonic clock, which stops during a suspend, is that
    /// much behind the boot clock.
    pub fn slept(boot: u64, slept: u64) -> Clocks {
        Clocks {
            boot: Duration::from_secs(boot),
            monotonic: Duration::from_secs(boot - slept),
        }
    }

    /// Runs `job` and every job that follows from it, each ending at `now`
    /// with the wall clock at `wall` seconds past the epoch. Gives the kinds
    /// of work that ran, in order.
    pub(super) fn drive_at(
        refresh: &mut Refresh,
        mut job: Option<Job>,
        now: Clocks,
        wall: i64,
    ) -> Vec<Work> {
        let mut ran = Vec::new();
        while let Some(next) = job {
            ran.push(next.work);
            let done = next.run_at(Time::from_unix(wall));
            job = refresh.finished(done, now);
        }
        ran
    }

    /// A provider that counts its rounds and answers each with the next
    /// result of its list, the last one again when the list runs out. Each
    /// forecast is given at the time of its round.
    pub struct Counting {
        pub rounds: std::sync::Mutex<u32>,
        results: Vec<Result<Forecast, ProviderError>>,
    }

    impl Counting {
        /// A provider with no round yet, whose rounds answer with `results`
        /// and give `model` each time that they succeed.
        pub fn new(results: Vec<Result<(), ProviderError>>, model: Forecast) -> Arc<Counting> {
            let with_model = |result: Result<(), ProviderError>| result.map(|()| model.clone());
            Counting::in_turn(results.into_iter().map(with_model).collect())
        }

        /// A provider with no round yet, whose rounds answer with `results`
        /// in turn, each good one with a forecast of its own.
        pub fn in_turn(results: Vec<Result<Forecast, ProviderError>>) -> Arc<Counting> {
            Arc::new(Counting {
                rounds: std::sync::Mutex::new(0),
                results,
            })
        }
    }

    impl Provider for Counting {
        fn identity(&self) -> &'static str {
            "counting"
        }

        fn kinds(&self) -> &'static [&'static str] {
            &[]
        }

        fn source(&self) -> crate::about::Source {
            crate::about::TEST_SOURCE
        }

        fn fetch(
            &self,
            _place: &Place,
            now: Time,
            _cache: &mut MemoryCache,
            _abandoned: &AtomicBool,
        ) -> Result<Forecast, ProviderError> {
            let mut rounds = self.rounds.lock().unwrap();
            let result = self.results[(*rounds as usize).min(self.results.len() - 1)].clone();
            *rounds += 1;
            result.map(|model| Forecast { now, ..model })
        }

        fn reads_as(&self, _kind: &str, _body: &[u8]) -> bool {
            true
        }

        fn cached_model(&self, _: &Place, _: Time, _: &mut MemoryCache) -> Option<Forecast> {
            None
        }
    }

    pub fn denver_settings() -> Settings {
        Settings {
            latitude: Some(39.7392),
            longitude: Some(-104.9903),
            ..Settings::default()
        }
    }

    /// Runs `job` and every job that follows from it at boot time `second`,
    /// the wall clock being `wall` seconds past the epoch plus `second`.
    /// Gives the number of jobs that ran.
    pub fn drive(refresh: &mut Refresh, job: Option<Job>, second: u64, wall: i64) -> u32 {
        let ran = drive_at(refresh, job, at(second), wall + second as i64);
        ran.len() as u32
    }

    fn counting(results: Vec<Result<(), ProviderError>>) -> Arc<Counting> {
        Counting::new(results, crate::provider::sample_model())
    }

    // With no place in the settings, no job ever starts: no cache file is
    // read and no request is made, whatever the clocks say.
    #[test]
    fn no_place_makes_no_job() {
        let provider = counting(vec![Ok(())]);
        let mut refresh = Refresh::new(provider.clone(), None);
        assert!(
            refresh
                .settings_changed(Settings::default(), at(0))
                .is_none()
        );
        for second in (0..100_000).step_by(30) {
            assert!(refresh.tick(at(second)).is_none());
        }
        assert_eq!(*provider.rounds.lock().unwrap(), 0);
        assert!(refresh.model().is_none());
    }

    // The first settings with a place start with the read of the disk
    // cache, and the first round follows it at once. While that round
    // runs, no second job starts; a tick with a suspend during it gives one
    // round right after it.
    #[test]
    fn the_disk_is_read_first_and_one_job_runs_at_a_time() {
        let provider = counting(vec![Ok(())]);
        let mut refresh = Refresh::new(provider.clone(), None);
        let load = refresh.settings_changed(denver_settings(), at(0)).unwrap();
        assert_eq!(load.work, Work::Load);
        assert!(refresh.tick(at(0)).is_none());
        let round = refresh
            .finished(load.run_at(Time::from_unix(0)), at(0))
            .unwrap();
        assert_eq!(round.work, Work::Round);
        assert!(refresh.poll(at(1)).is_none());

        refresh.tick(at(10));
        let woke = slept(100, 60);
        assert!(refresh.tick(woke).is_none());
        let again = refresh
            .finished(round.run_at(Time::from_unix(0)), woke)
            .unwrap();
        assert_eq!(again.work, Work::Round);
        assert_eq!(drive(&mut refresh, Some(again), 100, 0), 1);
        assert_eq!(*provider.rounds.lock().unwrap(), 2);
        assert!(refresh.model().is_some());
    }

    // A failed round leaves the model of the round before in place, with
    // the error beside it, and the next good round replaces both.
    #[test]
    fn a_failed_round_keeps_the_last_model() {
        let provider = counting(vec![Ok(()), Err(ProviderError::Network), Ok(())]);
        let mut refresh = Refresh::new(provider, None);
        let load = refresh.settings_changed(denver_settings(), at(0));
        drive(&mut refresh, load, 0, 1000);
        assert_eq!(refresh.model().unwrap().now, Time::from_unix(1000));

        let round = refresh.poll(at(900));
        drive(&mut refresh, round, 900, 1000);
        assert_eq!(refresh.model().unwrap().now, Time::from_unix(1000));
        assert_eq!(refresh.error(), Some(&ProviderError::Network));

        let round = refresh.poll(at(910));
        drive(&mut refresh, round, 910, 1000);
        assert_eq!(refresh.model().unwrap().now, Time::from_unix(1910));
        assert_eq!(refresh.error(), None);
    }

    // A new place drops the model of the old one and starts a round at
    // once, also during the wait of an error; the result of a round that
    // ran for the old place is not shown. A new unit starts nothing.
    #[test]
    fn a_new_place_starts_over_and_a_new_unit_only_changes_the_view() {
        let not_covered = ProviderError::NotCovered {
            wait_seconds: 86400,
        };
        let provider = counting(vec![Err(not_covered), Ok(())]);
        let mut refresh = Refresh::new(provider.clone(), None);
        let load = refresh.settings_changed(denver_settings(), at(0));
        drive(&mut refresh, load, 0, 0);
        assert!(refresh.model().is_none());
        assert!(refresh.poll(at(86399)).is_none());

        let celsius = Settings {
            unit: crate::config::UnitSetting::Celsius,
            ..denver_settings()
        };
        assert!(refresh.settings_changed(celsius.clone(), at(100)).is_none());
        assert_eq!(refresh.unit(), Unit::Celsius);

        let elsewhere = Settings {
            latitude: Some(40.0),
            ..celsius.clone()
        };
        let round = refresh
            .settings_changed(elsewhere.clone(), at(200))
            .unwrap();
        assert_eq!(round.place.text, "40.00,-104.99");

        // Back to the first place while the round of the second runs: the
        // round of the first starts at once, and the end of the other is
        // dropped.
        let back = refresh.settings_changed(celsius, at(201)).unwrap();
        assert_eq!(back.place.text, "39.74,-104.99");
        let dropped = refresh.finished(round.run_at(Time::from_unix(0)), at(202));
        assert!(dropped.is_none());
        assert!(refresh.model().is_none());
        drive(&mut refresh, Some(back), 202, 0);
        assert!(refresh.model().is_some());
    }

    /// Two ticks between which the boot clock moved 100 s and the
    /// monotonic clock 30 s, as across a suspend; gives the second.
    fn resume(refresh: &mut Refresh, from: u64) -> (Clocks, Option<Job>) {
        assert!(refresh.tick(at(from)).is_none());
        let woke = slept(from + 100, 70);
        (woke, refresh.tick(woke))
    }

    // With no place, a resume makes no round due, so the applet has no due
    // time to wake for. With a place, a resume while a round runs queues
    // one more; when that round fails with an error that asks for 300 s,
    // the queued round waits for the end of that wait, not for the resume.
    #[test]
    fn a_resume_makes_nothing_due_with_no_place_and_waits_for_an_error() {
        let not_covered = ProviderError::NotCovered { wait_seconds: 300 };
        let provider = counting(vec![Err(not_covered), Ok(())]);
        let mut refresh = Refresh::new(provider.clone(), None);
        assert!(
            refresh
                .settings_changed(Settings::default(), at(0))
                .is_none()
        );
        let (woke, job) = resume(&mut refresh, 100);
        assert!(job.is_none());
        assert_eq!(refresh.due(woke), None);

        let mut refresh = Refresh::new(provider.clone(), None);
        let load = refresh
            .settings_changed(denver_settings(), at(300))
            .unwrap();
        assert_eq!(load.work, Work::Load);
        let round = refresh
            .finished(load.run_at(Time::from_unix(0)), at(300))
            .unwrap();
        let (woke, job) = resume(&mut refresh, 310);
        assert!(job.is_none(), "a round runs already");
        let end = woke.boot.as_secs();
        assert!(
            refresh
                .finished(round.run_at(Time::from_unix(0)), woke)
                .is_none()
        );
        assert_eq!(refresh.due(woke), Some(Duration::from_secs(end + 300)));
        assert!(refresh.poll(at(end + 299)).is_none());
        let queued = refresh.poll(at(end + 300)).unwrap();
        assert_eq!(queued.work, Work::Round);
        assert_eq!(*provider.rounds.lock().unwrap(), 1);
    }
}
