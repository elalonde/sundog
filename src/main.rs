//! A weather applet for the COSMIC panel.
//!
//! The panel starts this binary and embeds its one window. The applet shows
//! an icon for the current weather and the current temperature beside it.

mod about;
mod applet;
mod cache;
mod config;
#[cfg(test)]
mod data_tests;
mod disk_cache;
mod geocoder;
mod hour_text;
mod http;
mod i18n;
mod icons;
#[cfg(test)]
mod install_tests;
mod links;
#[cfg(test)]
mod no_alerts_tests;
mod package;
mod panel;
mod places;
mod popup;
mod provider;
mod refresh;
mod schedule;
mod settings;
mod sky;
mod system;
#[cfg(test)]
mod test_inputs;
#[cfg(test)]
mod test_places;
#[cfg(test)]
mod test_provider;
#[cfg(test)]
mod test_values;
#[cfg(test)]
mod testing;
mod time;
mod units;
mod view;
mod viewed;
mod window;

/// Prints one line to standard error, where the panel's session log
/// collects the output of its applets. The line starts with the name of
/// this program, because the log mixes the lines of every applet. Every
/// line of the applet is printed here, so that none misses the name.
pub fn log(text: &str) {
    eprintln!("cosmic-ext-applet-sundog: {text}");
    #[cfg(test)]
    LOGGED.with(|logged| logged.borrow_mut().push(text.to_owned()));
}

#[cfg(test)]
thread_local! {
    /// The lines logged on this thread, so that a test can count the lines
    /// that an action logs. Tests take them through `take_logged`.
    static LOGGED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The lines logged on this thread since the last call.
#[cfg(test)]
pub fn take_logged() -> Vec<String> {
    LOGGED.with(|logged| logged.take())
}

fn main() -> cosmic::iced::Result {
    // First, while the process has one thread: the reading of the decimal
    // mark changes the process's locale for a moment.
    let system = system::System::read_at_start();
    // The language is chosen once, before any text is made. The log names
    // the catalogs chosen, so that a report of a wrong language shows what
    // the applet saw.
    let language = i18n::start(&i18n::Environment::from_process());
    log(&format!("language: {}", language.tags().join(", ")));
    let panel = panel::PanelInputs::from_environment();
    let open = popup::start_page(std::env::var_os(popup::OPEN_VARIABLE).as_deref()).unwrap_or_else(
        |line| {
            log(&line);
            None
        },
    );
    let start = applet::Start {
        panel,
        open,
        // A zone that cannot be read is logged once, here, since the times
        // then fall back to UTC.
        system_zone: popup::system_zone_name().inspect_err(|line| log(line)).ok(),
        system,
    };
    cosmic::app::run::<applet::Sundog>(window::app_settings(&start.panel), start)
}
