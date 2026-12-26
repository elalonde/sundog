//! The language of the applet's texts.
//!
//! Each language has one Fluent catalog, `<tag>/sundog.ftl` in the catalog
//! folder at the root of the crate, where the
//! tag is a language tag such as `de` or `pt-BR`. English is the reference:
//! its catalog holds every message, and it always ends the list of catalogs
//! in use, so that a message that another catalog lacks, or cannot format,
//! still shows its English text.
//!
//! The language is chosen once, at start, from the locale variables of the
//! environment, and holds until the applet ends: libcosmic and the system
//! read their own language at start too, and a popup that changed language
//! in one part only would be worse than one that waits for the next start.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use i18n_embed::fluent::FluentLanguageLoader;
use i18n_embed::unic_langid::LanguageIdentifier;
use i18n_embed::{I18nAssets, LanguageLoader};
use rust_embed::RustEmbed;

/// The catalogs of the catalog folder. A release build carries them inside the
/// binary, so the installed applet, the Flatpak among them, reads no catalog
/// file; a debug build reads the folder each time, which is what rust-embed
/// does by default.
#[derive(RustEmbed)]
#[folder = "i18n/"]
struct Embedded;

/// The name of the catalog file in the folder of each language.
const CATALOG_FILE: &str = "sundog.ftl";

/// The tag of the English catalog.
pub const ENGLISH: &str = "en";

/// The variables that decide the language, as the process has them: `None`
/// for a variable that is not set.
#[derive(Clone, Debug, Default)]
pub struct Environment {
    pub lc_all: Option<String>,
    pub lc_messages: Option<String>,
    pub lang: Option<String>,
    pub language: Option<String>,
}

impl Environment {
    /// The variables of this process. A value that is not valid UTF-8 is
    /// read with replacement characters, so it still counts as set but names
    /// no catalog.
    pub fn from_process() -> Self {
        let read = |name| std::env::var_os(name).map(|value| value.to_string_lossy().into_owned());
        Self {
            lc_all: read("LC_ALL"),
            lc_messages: read("LC_MESSAGES"),
            lang: read("LANG"),
            language: read("LANGUAGE"),
        }
    }
}

/// The locale of US English, whose language is the English catalog alone.
const US_ENGLISH: &str = "en_US.UTF-8";

/// An environment that names only the locale `LANG`.
fn lang_only(value: &str) -> Environment {
    Environment {
        lang: Some(value.to_owned()),
        ..Environment::default()
    }
}

/// The tags of the catalogs to use, the most preferred first, for the given
/// environment and the tags of the catalogs that exist. English ends the
/// list.
///
/// The locale name is the first of `LC_ALL`, `LC_MESSAGES` and `LANG` that
/// is set and not empty. With no locale name, or the C or POSIX locale, the
/// language is English and `LANGUAGE` is not read, as in GNU gettext. Else
/// the entries of `LANGUAGE`, when it has any, take the place of the locale
/// name: the locale name is then not tried at all, not even last. Each
/// candidate adds the catalog of its own tag, then that of its language
/// alone, and, when no catalog of the language alone exists, those of the
/// same language with a region, so that `pt` finds `pt-BR`.
pub fn choose(environment: &Environment, catalogs: &[String]) -> Vec<String> {
    let mut chosen: Vec<String> = Vec::new();
    for candidate in candidates(environment) {
        let Some(tag) = tag_of(candidate) else {
            continue;
        };
        for catalog in matching(&tag, catalogs) {
            if !chosen.contains(&catalog) {
                chosen.push(catalog);
            }
        }
    }
    if !chosen.iter().any(|tag| tag == ENGLISH) {
        chosen.push(ENGLISH.to_owned());
    }
    chosen
}

/// The names that may name a catalog, in order: the entries of `LANGUAGE`,
/// or else the locale name; none in the C or POSIX locale.
fn candidates(environment: &Environment) -> Vec<&str> {
    // A variable that is set but empty counts as unset.
    fn set(value: &Option<String>) -> Option<&str> {
        value.as_deref().filter(|value| !value.is_empty())
    }
    let Some(locale) = set(&environment.lc_all)
        .or_else(|| set(&environment.lc_messages))
        .or_else(|| set(&environment.lang))
    else {
        return Vec::new();
    };
    if locale == "C" || locale == "POSIX" || locale.starts_with("C.") {
        return Vec::new();
    }
    let entries: Vec<&str> = environment
        .language
        .as_deref()
        .unwrap_or_default()
        .split(':')
        .filter(|entry| !entry.is_empty())
        .collect();
    if entries.is_empty() {
        vec![locale]
    } else {
        entries
    }
}

/// The language tag of a locale name such as `de_AT.UTF-8` or `sv_SE@euro`:
/// the codeset and the modifier are dropped and `_` becomes `-`. `None` when
/// what is left is no tag, as for the entry `C`.
fn tag_of(name: &str) -> Option<LanguageIdentifier> {
    let name = name.split(['.', '@']).next().unwrap_or_default();
    if name.is_empty() {
        return None;
    }
    name.replace('_', "-").parse().ok()
}

/// The catalogs that one candidate tag adds, in order. Parsed tags compare
/// without regard to case.
fn matching(tag: &LanguageIdentifier, catalogs: &[String]) -> Vec<String> {
    let parsed: Vec<(&String, LanguageIdentifier)> = catalogs
        .iter()
        .filter_map(|catalog| Some((catalog, tag_of(catalog)?)))
        .collect();
    let alone = |id: &LanguageIdentifier| {
        id.language == tag.language
            && id.script.is_none()
            && id.region.is_none()
            && id.variants().len() == 0
    };
    let mut found: Vec<String> = Vec::new();
    found.extend(
        parsed
            .iter()
            .filter(|(_, id)| id == tag)
            .map(|(name, _)| (*name).clone()),
    );
    found.extend(
        parsed
            .iter()
            .filter(|(_, id)| alone(id))
            .map(|(name, _)| (*name).clone()),
    );
    if !parsed.iter().any(|(_, id)| alone(id)) {
        let mut regional: Vec<&String> = parsed
            .iter()
            .filter(|(_, id)| id.language == tag.language && id.region.is_some())
            .map(|(name, _)| *name)
            .collect();
        regional.sort();
        found.extend(regional.into_iter().cloned());
    }
    found
}

/// The catalog files that exist, each with the tag of its folder, in the
/// order of the tags. A file that is there but cannot be read has no bytes:
/// it is still a catalog that the choice can name, so that the start can
/// say in the log that it did not load.
pub struct Catalogs {
    files: Vec<(String, Option<Vec<u8>>)>,
}

impl Catalogs {
    /// The catalogs of the binary, or of the catalog folder in a debug build,
    /// which reads each file from the folder here.
    pub fn embedded() -> Self {
        Self::from_paths(Embedded::iter().map(|path| {
            let bytes = Embedded::get(&path).map(|file| file.data.into_owned());
            (path.into_owned(), bytes)
        }))
    }

    /// The catalogs of a folder laid out as the catalog folder is. Anything
    /// at the place of a catalog file makes its folder a catalog, as a file
    /// that cannot be read does in the catalog folder of a debug build; a
    /// folder at that place is a catalog file that nobody can read, root
    /// included, so a test can give one on any machine.
    #[cfg(test)]
    pub fn from_folder(folder: &std::path::Path) -> Self {
        let mut files = Vec::new();
        for entry in std::fs::read_dir(folder).unwrap() {
            let entry = entry.unwrap();
            let name = entry.file_name().to_string_lossy().into_owned();
            let file = entry.path().join(CATALOG_FILE);
            if file.exists() {
                files.push((format!("{name}/{CATALOG_FILE}"), std::fs::read(file).ok()));
            }
        }
        Self::from_paths(files.into_iter())
    }

    /// Keeps the files `<tag>/sundog.ftl`. A folder whose name is no
    /// language tag is left out here, because the Fluent loader would refuse
    /// every language, English too, if it were handed such a folder; a
    /// folder with no catalog file has no path here at all.
    fn from_paths(paths: impl Iterator<Item = (String, Option<Vec<u8>>)>) -> Self {
        let mut files: Vec<(String, Option<Vec<u8>>)> = paths
            .filter_map(|(path, bytes)| {
                let folder = path.strip_suffix(CATALOG_FILE)?.strip_suffix('/')?;
                let is_tag = !folder.contains('/') && folder.parse::<LanguageIdentifier>().is_ok();
                is_tag.then(|| (folder.to_owned(), bytes))
            })
            .collect();
        files.sort();
        Self { files }
    }

    /// The tags of the catalogs, in order.
    pub fn tags(&self) -> Vec<String> {
        self.files.iter().map(|(tag, _)| tag.clone()).collect()
    }

    /// A loader for one catalog alone. `None` when the catalog cannot be
    /// read at all, as when its file cannot be read or is not UTF-8: it then
    /// gives no message, and the next catalog in use answers. Lines that do
    /// not parse are left out and the rest of the catalog loads.
    fn load(&self, tag: &str) -> Option<FluentLanguageLoader> {
        let (_, bytes) = self.files.iter().find(|(name, _)| name == tag)?;
        let bytes = bytes.as_deref()?;
        let id: LanguageIdentifier = tag.parse().ok()?;
        // The loader's own fallback is the catalog itself, so that it loads
        // no second catalog; the fallback to English is done below.
        let loader = FluentLanguageLoader::new("sundog", id.clone());
        loader.load_languages(&OneCatalog(bytes), &[id]).ok()?;
        // With isolation on, Fluent puts the marks U+2068 and U+2069 around
        // each variable, and they would enter the drawn texts, the
        // accessible names and the log lines. Every catalog is written left
        // to right.
        loader.set_use_isolating(false);
        Some(loader)
    }
}

/// One catalog file, handed to the loader whatever path it asks for.
struct OneCatalog<'a>(&'a [u8]);

impl I18nAssets for OneCatalog<'_> {
    fn get_files(&self, _file_path: &str) -> Vec<Cow<'_, [u8]>> {
        vec![Cow::Borrowed(self.0)]
    }

    fn filenames_iter(&self) -> Box<dyn Iterator<Item = String> + '_> {
        Box::new(std::iter::empty())
    }
}

/// The language in use: the catalogs chosen, each loaded on its own.
pub struct Language {
    tags: Vec<String>,
    /// Each catalog that loaded, with its tag.
    loaders: Vec<(String, FluentLanguageLoader)>,
    /// The tags chosen whose catalog gave no message, because its file
    /// cannot be read or is not UTF-8.
    not_loaded: Vec<String>,
    english: Option<usize>,
    /// The tag of the first catalog that loaded, which gives most texts.
    first: Option<String>,
    /// How wide a text is drawn, when each message takes the widest of the
    /// texts of all the catalogs instead of the first that holds it.
    widest: Option<Width>,
}

/// How wide a text is drawn, in pixels.
pub type Width = Box<dyn Fn(&str) -> f32 + Send + Sync>;

impl Language {
    /// Chooses the catalogs for the environment among those given, and
    /// loads them.
    pub fn new(catalogs: &Catalogs, environment: &Environment) -> Self {
        let tags = choose(environment, &catalogs.tags());
        let mut loaders = Vec::new();
        let mut not_loaded = Vec::new();
        let mut english = None;
        let mut first = None;
        for tag in &tags {
            let Some(loader) = catalogs.load(tag) else {
                not_loaded.push(tag.clone());
                continue;
            };
            if tag == ENGLISH {
                english = Some(loaders.len());
            }
            first.get_or_insert_with(|| tag.clone());
            loaders.push((tag.clone(), loader));
        }
        Self {
            tags,
            loaders,
            not_loaded,
            english,
            first,
            widest: None,
        }
    }

    /// Every catalog given, each message taking the widest of its texts in
    /// them by `width`. No user ever sees this language: it shows the
    /// longest text that any translation gives each message, so that a
    /// check of the layout finds every text that is too long for the
    /// popup at once.
    #[cfg(test)]
    pub fn widest(catalogs: &Catalogs, width: Width) -> Self {
        let mut tags = catalogs.tags();
        tags.retain(|tag| tag != ENGLISH);
        tags.push(ENGLISH.to_owned());
        // The entries of `LANGUAGE` are read only under a locale that is
        // not C, so the locale names English too.
        let environment = Environment {
            language: Some(tags.join(":")),
            ..lang_only(US_ENGLISH)
        };
        let mut language = Self::new(catalogs, &environment);
        language.widest = Some(width);
        language
    }

    /// The tags that the choice gave, the most preferred first, whether or
    /// not each catalog loaded: the start's log line names them as chosen,
    /// and `not_loaded` says which of them gave no message.
    pub fn tags(&self) -> &[String] {
        &self.tags
    }

    /// The tags chosen whose catalog gave no message, in the order of the
    /// choice.
    pub fn not_loaded(&self) -> &[String] {
        &self.not_loaded
    }

    /// The language that a search for a place asks its names in: the
    /// language part of the first catalog in use, in lower case, as `pt`
    /// for `pt-BR`. The geocoder documents no region forms, so the region
    /// is left out. It is the language that the applet shows, not the one
    /// the locale names, so that a locale with no catalog of its own gets
    /// the names in English, as the rest of the page.
    pub fn search_language(&self) -> String {
        self.first
            .as_deref()
            .and_then(|tag| tag.parse::<LanguageIdentifier>().ok())
            .map_or_else(
                || ENGLISH.to_owned(),
                |tag| tag.language.as_str().to_ascii_lowercase(),
            )
    }

    /// The text of a message, from the first catalog in use that holds it.
    /// A message that names a variable the code does not pass, or a term or
    /// message that does not exist, is formatted by Fluent with the faulty
    /// reference in braces, as `{$x}`; such a text is never shown, and the
    /// English text is shown instead.
    pub fn text(&self, id: &str, args: &[(&str, &str)]) -> String {
        let (tag, text) = match &self.widest {
            None => self.first_text(id, args),
            Some(width) => self.widest_text(id, args, width),
        };
        SAID.with_borrow_mut(|said| {
            if let Some(said) = said {
                said.push(Said {
                    id: id.to_owned(),
                    tag: tag.to_owned(),
                    text: text.clone(),
                });
            }
        });
        text
    }

    /// The text of a message from the first catalog in use that holds it,
    /// with the tag of the catalog that gave it.
    fn first_text(&self, id: &str, args: &[(&str, &str)]) -> (&str, String) {
        for (index, (tag, loader)) in self.loaders.iter().enumerate() {
            match format(loader, id, args) {
                None => continue,
                Some(Ok(text)) => return (tag, text),
                Some(Err(faulty)) => {
                    let english = self
                        .english
                        .filter(|english| *english != index)
                        .and_then(|english| format(&self.loaders[english].1, id, args));
                    return match english {
                        Some(Ok(text) | Err(text)) => (ENGLISH, text),
                        None => (tag, faulty),
                    };
                }
            }
        }
        // The English catalog holds every message that fl! accepts, so this
        // is reached only for an ID that no code can name.
        (ENGLISH, id.to_owned())
    }

    /// The widest text of a message among the catalogs that format it
    /// without an error, with the tag of the catalog that gave it.
    fn widest_text(&self, id: &str, args: &[(&str, &str)], width: &Width) -> (&str, String) {
        let mut found = self.first_text(id, args);
        let mut widest = width(&found.1);
        for (tag, loader) in &self.loaders {
            if let Some(Ok(text)) = format(loader, id, args) {
                let wide = width(&text);
                if wide > widest {
                    widest = wide;
                    found = (tag, text);
                }
            }
        }
        found
    }

    /// The text of a message with no variables; fl! calls it.
    pub fn get(&self, id: &str) -> String {
        self.text(id, &[])
    }

    /// The text of a message with its variables, each given as text; fl!
    /// calls it. A number reaches a message only as text that the code
    /// formatted, so Fluent's own number formatting never runs.
    pub fn get_args_concrete(&self, id: &str, args: HashMap<&str, String>) -> String {
        let args: Vec<(&str, &str)> = args
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect();
        self.text(id, &args)
    }
}

/// The text of a message in one catalog: `None` when the catalog lacks it,
/// and an error with Fluent's text when formatting it failed.
fn format(
    loader: &FluentLanguageLoader,
    id: &str,
    args: &[(&str, &str)],
) -> Option<Result<String, String>> {
    loader
        .with_fluent_message_and_bundle(id, |message, bundle| {
            let pattern = message.value()?;
            let values = args.iter().copied().collect();
            let mut errors = Vec::new();
            let text = bundle
                .format_pattern(pattern, Some(&values), &mut errors)
                .into_owned();
            Some(if errors.is_empty() {
                Ok(text)
            } else {
                Err(text)
            })
        })
        .flatten()
}

/// The language of a process: none until the start chooses it, and then
/// that one until the process ends. A text is never the moment of the
/// choice, so the language does not depend on whether a text came before
/// the start.
struct Choice {
    language: OnceLock<Language>,
    /// Whether a text made before the choice has been logged, so that the
    /// log says it once.
    early_text_logged: AtomicBool,
}

impl Choice {
    const fn new() -> Self {
        Self {
            language: OnceLock::new(),
            early_text_logged: AtomicBool::new(false),
        }
    }

    /// Chooses the language among `catalogs` for `environment` and logs the
    /// choice. A later call keeps the first choice and logs nothing.
    fn start(&self, catalogs: &Catalogs, environment: &Environment) -> &Language {
        self.language.get_or_init(|| {
            let language = Language::new(catalogs, environment);
            // The line of the choice names every tag chosen, as reports and
            // tests read it, so a catalog that gave nothing is named on a
            // line of its own before it; otherwise a translator whose new
            // catalog cannot be read would see English everywhere and a log
            // that says the catalog is in use.
            for tag in language.not_loaded() {
                crate::log(&format!("catalog {tag} not loaded"));
            }
            crate::log(&format!("language: {}", language.tags().join(", ")));
            language
        })
    }

    /// The language that a text is made in. Before the choice it is
    /// English, and the first such text says so in the log, so that a text
    /// made too early shows a language that the log explains.
    fn current(&self) -> &Language {
        if let Some(language) = self.language.get() {
            return language;
        }
        if !self.early_text_logged.swap(true, Ordering::Relaxed) {
            crate::log("text made before the language was chosen: English");
        }
        english_only()
    }
}

static LANGUAGE: Choice = Choice::new();

/// Chooses the language of the process from the given environment and
/// writes the choice to the log. Only `main` calls it, once at start,
/// before the applet draws a text. A test does not call it, because the
/// process has one language and the tests share the process; a test
/// chooses a language for its own thread with `testing::english()`.
pub fn start(environment: &Environment) {
    LANGUAGE.start(&Catalogs::embedded(), environment);
}

/// The language in use: the one that the start chose, or English before
/// the start. A thread inside [`in_english`] gets English.
pub fn language() -> &'static Language {
    if IN_ENGLISH.get() {
        return english_only();
    }
    unchosen()
}

/// The language of a thread that chose none for itself: the start's.
#[cfg(not(test))]
fn unchosen() -> &'static Language {
    LANGUAGE.current()
}

/// The language of a test thread: the one it chose for itself, or else
/// the one that the process's own environment gives, as the start would
/// choose it. So a test that compares a text with English and skips the
/// choice fails under another locale, where English before the start
/// would hide the missing choice.
#[cfg(test)]
fn unchosen() -> &'static Language {
    testing::chosen().unwrap_or_else(testing::of_process)
}

/// One text formatted while [`recorded`] listened: the message, the tag
/// of the catalog that gave the text, and the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    pub id: String,
    pub tag: String,
    pub text: String,
}

/// Runs `make` and gives, with its result, every text that it formatted
/// on this thread, in order. A check of the layout reads which message
/// each drawn text is, and in which language, from this list.
pub fn recorded<T>(make: impl FnOnce() -> T) -> (T, Vec<Said>) {
    // The earlier list comes back even when `make` panics, so that a
    // failed check never leaves the thread recording. A recording inside
    // another hands its texts on to the outer list, which otherwise would
    // miss them, and a check of the outer texts would pass on a text that
    // is cut.
    struct Restore(Option<Vec<Said>>);
    impl Drop for Restore {
        fn drop(&mut self) {
            let inner = SAID.take().unwrap_or_default();
            let mut outer = self.0.take();
            if let Some(outer) = &mut outer {
                outer.extend(inner);
            }
            SAID.set(outer);
        }
    }
    let restore = Restore(SAID.replace(Some(Vec::new())));
    let made = make();
    let said = SAID.with_borrow(|said| said.clone().unwrap_or_default());
    drop(restore);
    (made, said)
}

std::thread_local! {
    /// The texts formatted on this thread while [`recorded`] runs.
    static SAID: std::cell::RefCell<Option<Vec<Said>>> = const { std::cell::RefCell::new(None) };
    /// Whether this thread formats a text that stays English in every
    /// language; `in_english` sets it.
    static IN_ENGLISH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The English catalog alone, as the applet uses it for a US English
/// locale.
fn english_only() -> &'static Language {
    static ONE: OnceLock<Language> = OnceLock::new();
    ONE.get_or_init(|| Language::new(&Catalogs::embedded(), &lang_only(US_ENGLISH)))
}

/// Runs `make` with English as the language in use on this thread, for a
/// text that is a report for the maintainer and so stays English whatever
/// the user's language: the details that the About page copies. The same
/// code then gives the page in the user's language and the report in
/// English, so the two cannot drift apart.
pub fn in_english<T>(make: impl FnOnce() -> T) -> T {
    // The earlier value comes back even when `make` panics, so that a
    // failed report never leaves the thread's later texts in English.
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            IN_ENGLISH.set(self.0);
        }
    }
    let _restore = Restore(IN_ENGLISH.replace(true));
    make()
}

/// The choice of a language for the tests. The tests of one binary run in
/// one process, each on its own thread, and the language of the process is
/// chosen once; so a test chooses a language for its own thread, and every
/// text that the thread formats from then on is in that language. A test
/// that compares a text with English chooses English first, so that the
/// locale of the account that runs it cannot change the text.
#[cfg(test)]
pub mod testing {
    use super::{
        CATALOG_FILE, Catalogs, ENGLISH, Embedded, Environment, Language, english_only, lang_only,
    };
    use std::cell::Cell;
    use std::sync::OnceLock;

    thread_local! {
        static CHOSEN: Cell<Option<&'static Language>> = const { Cell::new(None) };
    }

    /// The language that this thread chose, if it chose one.
    pub(super) fn chosen() -> Option<&'static Language> {
        CHOSEN.get()
    }

    /// The language that the process's own environment gives, made once.
    pub(super) fn of_process() -> &'static Language {
        static ONE: OnceLock<Language> = OnceLock::new();
        ONE.get_or_init(|| Language::new(&Catalogs::embedded(), &Environment::from_process()))
    }

    /// Chooses `language` for this thread.
    pub fn choose(language: &'static Language) {
        CHOSEN.set(Some(language));
    }

    /// Chooses English for this thread, as the applet chooses it for a US
    /// English locale, among the catalogs that the applet carries.
    pub fn english() -> &'static Language {
        let language = english_only();
        CHOSEN.set(Some(language));
        language
    }

    /// Chooses the Esperanto test catalog for this thread, served with the
    /// English catalog alone, so that a message that the test catalog
    /// lacks shows its English text and no test reads a translation that
    /// the applet ships. The test catalog translates a few messages of
    /// each part of the applet, and no release holds it.
    pub fn esperanto() -> &'static Language {
        static ONE: OnceLock<Language> = OnceLock::new();
        let language = ONE.get_or_init(|| {
            let english_path = format!("{ENGLISH}/{CATALOG_FILE}");
            let english = Embedded::get(&english_path).unwrap().data.into_owned();
            let test_catalog = crate::testing::data("loc/eo").join(CATALOG_FILE);
            let files = [
                (english_path, Some(english)),
                (
                    format!("eo/{CATALOG_FILE}"),
                    Some(std::fs::read(test_catalog).unwrap()),
                ),
            ];
            Language::new(&Catalogs::from_paths(files.into_iter()), &lang_only("eo"))
        });
        CHOSEN.set(Some(language));
        language
    }
}

/// The text of a message in the language in use, as `fl!("hour-now")` or
/// `fl!("hour-text-temp", temp = text)`. The message ID and the names of
/// the variables are checked against the English catalog when the code
/// compiles, so an unknown ID or variable is a build error. Each value is
/// text that the code formatted.
macro_rules! fl {
    ($id:literal) => {
        i18n_embed_fl::fl!($crate::i18n::language(), $id)
    };
    ($id:literal, $($name:ident = $value:expr),+ $(,)?) => {
        i18n_embed_fl::fl!($crate::i18n::language(), $id, $($name = $value),+)
    };
}
pub(crate) use fl;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{data, read_tsv, scratch};

    /// A cell of the fixture tables: `-` for a variable that is not set,
    /// an empty cell for one that is set but empty.
    fn variable(cell: &str) -> Option<String> {
        (cell != "-").then(|| cell.to_owned())
    }

    fn list(cell: &str) -> Vec<String> {
        cell.split(',').map(str::to_owned).collect()
    }

    // Each row of the table of choices sets the four variables and lists the
    // catalogs that exist; the choice gives the tags of that row, in order,
    // with English last.
    #[test]
    fn each_environment_of_the_table_gives_its_catalogs() {
        let rows = read_tsv("expected/loc/choice.tsv");
        assert_eq!(rows.len(), 30);
        for row in rows {
            let environment = Environment {
                lc_all: variable(&row["LC_ALL"]),
                lc_messages: variable(&row["LC_MESSAGES"]),
                lang: variable(&row["LANG"]),
                language: variable(&row["LANGUAGE"]),
            };
            assert_eq!(
                choose(&environment, &list(&row["catalogs"])),
                list(&row["chosen"]),
                "case {}",
                row["case"]
            );
        }
    }

    /// A new folder laid out as the catalog folder is, with the English catalog of the
    /// product alone.
    fn english_folder(name: &str) -> std::path::PathBuf {
        let folder = scratch(&format!("languages-{name}"));
        std::fs::create_dir(folder.join(ENGLISH)).unwrap();
        let english = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("i18n/en");
        std::fs::copy(
            english.join(CATALOG_FILE),
            folder.join(ENGLISH).join(CATALOG_FILE),
        )
        .unwrap();
        folder
    }

    /// The English folder with the folders of one faulty case. A folder
    /// that the case names but git cannot keep, because it holds no file, is
    /// made empty.
    fn faulty_folder(case: &str, folders: &[String]) -> std::path::PathBuf {
        let folder = english_folder(case);
        let source = data("loc/faulty").join(case);
        for name in folders {
            std::fs::create_dir(folder.join(name)).unwrap();
            let file = source.join(name).join(CATALOG_FILE);
            if file.exists() {
                std::fs::copy(&file, folder.join(name).join(CATALOG_FILE)).unwrap();
            }
        }
        folder
    }

    // Each faulty case is served with English from a folder of its own, with
    // LANG=eo. The folders that are no tag or hold no catalog are left out
    // and the others load; the tags chosen and the texts of the two messages
    // are those of the table: a message that is missing, broken or names
    // what does not exist shows its English text, and a catalog that is not
    // UTF-8 gives no message at all.
    #[test]
    fn each_faulty_catalog_gives_the_texts_of_the_table() {
        let rows = read_tsv("expected/loc/fallback.tsv");
        assert_eq!(rows.len(), 18);
        for row in rows {
            let case = &row["case"];
            let folder = faulty_folder(case, &list(&row["folders"]));
            let catalogs = Catalogs::from_folder(&folder);
            assert_eq!(catalogs.tags(), ["en", "eo"], "case {case}");
            let language = Language::new(&catalogs, &lang_only("eo"));
            assert_eq!(language.tags(), list(&row["chosen"]), "case {case}");
            assert_eq!(language.text(&row["id"], &[]), row["text"], "case {case}");
            // Only the catalog that is not UTF-8 gives nothing; one with
            // lines that do not parse still loads.
            let not_loaded: &[&str] = if case == "not-utf8" { &["eo"] } else { &[] };
            assert_eq!(language.not_loaded(), not_loaded, "case {case}");
        }
    }

    // The test catalog's message with a variable gets the value as it is
    // given, with no isolation marks around it, and English does the same
    // for a message that the test catalog lacks.
    #[test]
    fn a_variable_is_put_in_with_no_marks_around_it() {
        let folder = english_folder("variables");
        std::fs::create_dir(folder.join("eo")).unwrap();
        std::fs::copy(
            data("loc/eo").join(CATALOG_FILE),
            folder.join("eo").join(CATALOG_FILE),
        )
        .unwrap();
        let language = Language::new(&Catalogs::from_folder(&folder), &lang_only("eo"));
        assert_eq!(language.tags(), ["eo", "en"]);
        assert_eq!(
            language.text("hour-text-temp", &[("temp", "5°C")]),
            "Temperaturo 5°C."
        );
        assert_eq!(
            language.text("hour-text-wind", &[("speed", "5 km/h")]),
            "Wind 5 km/h."
        );
    }

    // With a language made from an environment with no locale variable set,
    // fl! gives the English text of a message, with and without a variable.
    #[test]
    fn fl_gives_the_english_text_with_no_locale_set() {
        // The language is made as `start` makes it, but chosen for this
        // thread alone: `start` keeps the first language of the process,
        // which another test may already have taken from the locale of the
        // account that runs the tests.
        let language: &'static Language = Box::leak(Box::new(Language::new(
            &Catalogs::embedded(),
            &Environment::default(),
        )));
        testing::choose(language);
        assert_eq!(language.tags(), ["en"]);
        // Called by its path, as the other modules of the applet call it.
        assert_eq!(crate::i18n::fl!("hour-now"), "Now");
        assert_eq!(
            crate::i18n::fl!("hour-text-temp", temp = "37°F"),
            "Temperature 37°F."
        );
    }

    // A search for a place asks the names in the language part of the
    // first catalog in use. With stand-in Brazilian and Austrian catalogs
    // beside English, a Brazilian locale asks Portuguese and an Austrian
    // one German, with no region; a Japanese locale, which has no catalog,
    // asks English, as the page it sees. The Esperanto test catalog asks
    // Esperanto, and English asks English.
    #[test]
    fn a_search_asks_the_language_of_the_first_catalog_in_use() {
        let english = Embedded::get(&format!("{ENGLISH}/{CATALOG_FILE}"))
            .unwrap()
            .data
            .into_owned();
        let catalogs = Catalogs::from_paths(
            [ENGLISH, "pt-BR", "de-AT"]
                .into_iter()
                .map(|tag| (format!("{tag}/{CATALOG_FILE}"), Some(english.clone()))),
        );
        for (locale, tags, asked) in [
            ("pt_BR.UTF-8", vec!["pt-BR", ENGLISH], "pt"),
            ("de_AT.UTF-8", vec!["de-AT", ENGLISH], "de"),
            ("ja_JP.UTF-8", vec![ENGLISH], ENGLISH),
        ] {
            let language = Language::new(&catalogs, &lang_only(locale));
            assert_eq!(language.tags(), tags, "{locale}");
            assert_eq!(language.search_language(), asked, "{locale}");
        }
        assert_eq!(testing::esperanto().search_language(), "eo");
        assert_eq!(testing::english().search_language(), ENGLISH);
    }

    /// A catalog folder under the build folder with the English catalog and
    /// stand-in German and French catalogs that hold one message each. The
    /// German file gets the given bytes; with none, a folder takes the place
    /// of the German file, so that it cannot be read.
    fn german_and_french(name: &str, german: Option<&[u8]>) -> Catalogs {
        let folder = english_folder(&format!("start-{name}"));
        for tag in ["de", "fr"] {
            std::fs::create_dir(folder.join(tag)).unwrap();
        }
        let german_file = folder.join("de").join(CATALOG_FILE);
        match german {
            Some(bytes) => std::fs::write(german_file, bytes).unwrap(),
            None => std::fs::create_dir(german_file).unwrap(),
        }
        std::fs::write(
            folder.join("fr").join(CATALOG_FILE),
            "hour-now = Maintenant\n",
        )
        .unwrap();
        Catalogs::from_folder(&folder)
    }

    /// A German locale that asks German first, then French.
    fn german_then_french() -> Environment {
        Environment {
            language: Some("de:fr".to_owned()),
            ..lang_only("de_DE.UTF-8")
        }
    }

    // The start chooses German, then French. A German catalog that is not
    // UTF-8, or whose file cannot be read, is named on its own log line
    // before the line of the choice, which still names it, and the message
    // comes from French. A good German catalog, and one with a line that
    // does not parse, load and give no such line.
    #[test]
    fn a_catalog_that_does_not_load_is_logged_before_the_language_line() {
        crate::take_logged();
        let not_utf8 = b"\xff\xfehour-now = Jetzt\n";
        for (case, german) in [("not-utf8", Some(&not_utf8[..])), ("unreadable", None)] {
            let choice = Choice::new();
            let language = choice.start(&german_and_french(case, german), &german_then_french());
            assert_eq!(
                crate::take_logged(),
                ["catalog de not loaded", "language: de, fr, en"],
                "{case}"
            );
            assert_eq!(language.get("hour-now"), "Maintenant", "{case}");
        }
        let good = b"hour-now = Jetzt\n";
        let broken_line = b"hour-text-none { $\nhour-now = Jetzt\n";
        for (case, german) in [("good", &good[..]), ("broken-line", &broken_line[..])] {
            let choice = Choice::new();
            let catalogs = german_and_french(case, Some(german));
            let language = choice.start(&catalogs, &german_then_french());
            assert_eq!(crate::take_logged(), ["language: de, fr, en"], "{case}");
            assert_eq!(language.get("hour-now"), "Jetzt", "{case}");
        }
    }

    // A text made before the start is English, and only the first such
    // text writes a log line. The start then chooses from its environment,
    // and every later text gets that choice: no text chooses again, and a
    // second start changes nothing.
    #[test]
    fn a_text_before_the_start_is_english_and_the_start_still_chooses() {
        crate::take_logged();
        let choice = Choice::new();
        assert_eq!(choice.current().get("hour-now"), "Now");
        assert_eq!(
            crate::take_logged(),
            ["text made before the language was chosen: English"]
        );
        assert_eq!(choice.current().get("hour-now"), "Now");
        assert!(crate::take_logged().is_empty());

        let catalogs = german_and_french("after-a-text", Some(b"hour-now = Jetzt\n"));
        let started = choice.start(&catalogs, &german_then_french());
        assert_eq!(crate::take_logged(), ["language: de, fr, en"]);
        assert!(std::ptr::eq(choice.current(), started));
        assert_eq!(choice.current().get("hour-now"), "Jetzt");

        choice.start(&catalogs, &Environment::default());
        assert_eq!(choice.current().tags(), ["de", "fr", "en"]);
        assert!(crate::take_logged().is_empty());
    }

    // A report made in English while the thread shows the Esperanto test
    // catalog leaves the later texts in Esperanto, also when making the
    // report panics.
    #[test]
    fn the_language_comes_back_after_an_english_report() {
        testing::esperanto();
        let text = || crate::i18n::fl!("hour-text-temp", temp = "5°C");
        assert_eq!(text(), "Temperaturo 5°C.");
        assert_eq!(in_english(text), "Temperature 5°C.");
        assert_eq!(text(), "Temperaturo 5°C.");
        let failed = std::panic::catch_unwind(|| {
            in_english(|| {
                text();
                panic!("the report failed");
            })
        });
        assert!(failed.is_err());
        assert_eq!(text(), "Temperaturo 5°C.");
    }

    // A recording inside another gives its own texts, and the outer
    // recording lists them too, in the order in which they were made.
    #[test]
    fn a_recording_inside_another_hands_its_texts_on() {
        let language = testing::english();
        let (inner, outer) = recorded(|| {
            language.get("hour-now");
            let ((), inner) = recorded(|| {
                language.get("hour-text-none");
            });
            language.get("hour-now");
            inner
        });
        let ids = |said: &[Said]| said.iter().map(|said| said.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&inner), ["hour-text-none"]);
        assert_eq!(ids(&outer), ["hour-now", "hour-text-none", "hour-now"]);
    }
}
