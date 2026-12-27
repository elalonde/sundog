# Changes

The changes of each release of Sundog, the newest first.

## 1.1.0

Sundog 1.1.0 makes a new weather alert much easier to notice on the
panel, adds a Debian package for Pop!_OS, and fixes fourteen bugs.

### New

A new alert now makes the panel icon blink between the weather icon and
a large `!` that is red, amber or grey by how serious the alert is.
Before, only a small `!` badge in the corner of the icon blinked, and
it was easy to miss. When you open the popup, the blink stops and the
small badge stays for as long as the alert lasts.

The new setting `Alert icon`, under `Alerts` on the settings page,
chooses what blinks: `Large "!"`, the default, or `Small badge`, the
blink as it was. Each choice shows a picture of its icon. The setting
is greyed out while `Alert mark on the panel` is `Steady (no blink)` or
`Off`, because nothing blinks then.

The release now has a Debian package for Pop!_OS 24.04 and newer on
amd64 (x86_64). It installs Sundog for every account on the computer,
where the Flatpak installs it for your account only. Unlike the Flatpak
from COSMIC Store, the package does not update itself. The README has
the commands to install it, update it and remove it.

### Fixed

Forecasts and alerts:

- A fault at the US National Weather Service could switch a US place to
  Open-Meteo for good, which also took away its alerts. Sundog now
  switches a place only when the service says that the place is outside
  its area, and checks such a place again at each start and once a day.
- After the computer's clock had run ahead and been set back, the
  forecast and the alerts could stop updating until the real time
  caught up.
- Turning on `Show US NWS alerts with other weather sources` right
  after a forecast had failed to load could leave the place without
  alerts for up to a day.
- Switching quickly through several places could make the forecast of
  the last one fail to load. Sundog now stops loading a place when you
  leave it.
- An alert that you had already seen could blink again after a restart
  when Sundog had failed to save which alerts you had seen.

Places and settings:

- A click on a place in `My places`, or on its bin, could switch to or
  remove a different place when the list changed at the same moment.
- After two quick changes of one setting, the first choice could show
  again for a moment.
- A places file edited by hand, with the current place after its tenth
  entry, left the panel waiting for a forecast that never came.

The popup:

- A screen reader's click always went to the first button of the popup,
  whichever button you had chosen. It now goes to the button you chose.
- Holding Enter or Space on an hour, or on the crossed-out bell of a
  place without alerts, opened and closed its text over and over.
- A click on the crossed-out bell while it had the keyboard focus
  closed its text and opened it again.
- The card that opens when you click an hour could point at the wrong
  hour, or at none.

The panel and the Flatpak:

- The tooltip of the panel icon could appear too soon when the pointer
  left the icon and came back.
- The Flatpak now includes the file `THIRD-PARTY-NOTICES` that its
  source offer points to, and drops an unused build tool of about 5 MB.

### Upgrading

There is nothing to do: your places and settings carry over. To keep
the earlier blink, choose `Small badge`. The choice is stored in the
one new config key, `alert_icon`.

The Debian package and the Flatpak read the same settings, so install
one of them, not both. To switch, remove one and install the other.

The release has the Flatpak bundle `sundog-1.1.0.flatpak`, the Debian
package `cosmic-ext-applet-sundog_1.1.0_amd64.deb` and the source
archive `sundog-1.1.0-source.tar.gz`.

## 1.0.4

What changed: some of the Swedish texts are better. The wind tile now says
"vindbyar" for gusts. It said "byar", which can also mean showers or
villages. Hours are "tim" in a sentence, such as "Uppdaterad för 5 tim
sedan", and in the choices for how often Sundog refreshes.

Old data is now marked "Inaktuellt", and the high and the low of the day
are "Högsta" and "Lägsta". Today and tonight are "Idag" and "Ikväll".

Thanks to Luna Jernberg (bittin on GitHub) for work on the Swedish texts.
Corrections to any language are welcome.

Sundog can now also be installed from COSMIC Store. The README has the
steps.

Files and formats: no new setting. The settings, the cache and the alerts
that were seen keep their files and their format. The release has the
bundle sundog-1.0.4.flatpak and the source archive
sundog-1.0.4-source.tar.gz.

Migration: none needed.

## 1.0.3

What changed: a forecast of rain and snow together now has the icon and
the words for rain and snow, on the panel, in its tooltip, and in the
hours and days of the popup. Before, Sundog showed only snow or only
rain.

The US National Weather Service can send its code for snow with a text
such as "Chance Rain And Snow", and Sundog went by the code. It now reads
the text too when the code names one kind of precipitation. The same
holds for rain or snow mixed with sleet or with freezing rain. A period
that starts dry keeps the icon of its first part.

Open-Meteo has no code for rain and snow together, so Sundog now looks at
the hourly amounts of precipitation and of snow. A day with rain in the
morning and snow in the evening shows both. A trace of one kind does not
change the icon.

For people who build Sundog: the check of the comments and docs is now
`make comment-lint`, and its script is `tools/comment-lint.sh`. They were
`make lint-a` and `tools/lint-a.sh`. What the check refuses is the same.

Files and formats: no new setting and no new request to a weather
service. The settings, the cache and the alerts that were seen keep their
files and their format. The release has the bundle sundog-1.0.3.flatpak
and the source archive sundog-1.0.3-source.tar.gz.

Migration: none needed.

## 1.0.2

What changed: the program is now named `cosmic-ext-applet-sundog`; it was
`cosmic-applet-sundog`. The COSMIC naming rules keep the prefix `cosmic-`
for System76's own projects and ask other projects to use `cosmic-ext-`.
Each line that the applet writes to the log now starts with the new name.
The name Sundog and the app ID `io.github.elalonde.sundog` stay.

The app icon no longer has a blue tile behind the sun. Its background is
transparent, so in a store, the launcher or the settings it sits on the
page like the icons beside it.

The weather, the settings and what the applet shows do not change.

For people who build Sundog: the Cargo package has the new name too, so a
build makes `target/release/cosmic-ext-applet-sundog`. The Flatpak
runtimes and the scratch folders of the test tools, which can take
several gigabytes, were in a fixed folder. They are now in the folder
that `SUNDOG_CACHE_DIR` names, which must be an absolute path. If you
don't set it, the tools use
`${XDG_CACHE_HOME:-$HOME/.cache}/sundog-build`.

Files and formats: no new setting. The settings, the cache and the alerts
that were seen keep their files and their format. The program's file is
now `cosmic-ext-applet-sundog`. The release has the bundle
sundog-1.0.2.flatpak and the source archive sundog-1.0.2-source.tar.gz.

Migration: none needed if you install the bundle or a package. The panel
keeps Sundog, with its places and settings, on the upgrade. A script or a
log filter that names `cosmic-applet-sundog` needs the new name.

Requested by: the maintainer, to prepare Sundog for the COSMIC Flatpak
repository and the list of COSMIC applets.

Units: 0 minor, 6 patch, 9 none

## 1.0.1

What changed: the README is rewritten from a blank page in plain prose.
Its opening shows a picture of the popup and gives an overview of every
feature of Sundog: the panel icon and its tooltip, the hours and days of
the popup, the alerts, the two weather sources, the settings, the
forecast kept for when you are offline, the About page, the theme and
font, and the languages. Further down, pictures show the settings page
and an alert card in the popup. The alt text of the app icon now says
what the icon shows: a yellow sun with a puppy's face and floppy brown
ears, on a blue sky. The description that software centres show now
names both weather sources: the US National Weather Service for places
in the United States and its territories, and Open-Meteo for places
elsewhere, or for a US place when you choose it in the settings. The
applet itself does not change.

For contributors: the README tests no longer measure its prose or
its structure; they check only facts that can be wrong, such as the
place examples, the unit choices, the pictures and the app icon. A new
target, `make screenshots`, makes the pictures of the settings page and
of the alert again in a headless sway session, from saved answers and
with no network; it needs grim and is not part of `make check`. The
picture of the popup is a fixed file taken on a COSMIC desktop.
The comment and docs check, tools/lint-a.sh, now reads only the path of
a file that has a NUL byte, such as a picture, since its bytes would
match the patterns by chance.
CI keeps only the downloaded crates in its cache, no longer the build
folder, and removes the build folder before the cache is saved. The
build folder never fit on the disk of the runner, and when the full
disk also stopped the runner's log, a run failed after make check had
passed.

Files and formats: no new file and no new setting. The settings, the
cache and the alerts that were seen keep their files and their format.
The release has the bundle sundog-1.0.1.flatpak and the source archive
sundog-1.0.1-source.tar.gz.

Migration: none needed.

Requested by: the maintainer, after reading the README of 1.0.0.

Units: 0 minor, 9 patch, 11 none

## 1.0.0

What changed: a click on an hour of the hours card, or Enter on an hour
reached with the Tab key, now opens a written forecast of that hour under
the card: its conditions, the temperature and what it feels like, the
wind and its gusts, the chance and amount of rain or snow, the humidity
and the dew point. A second click on the same hour, Escape, `Back to now`
or a press on a day closes it, and a click on another hour moves it
there. With the pointer over an hour, a tooltip now gives its forecast in
a few words, as over a day, with the National Weather Service and with
Open-Meteo. Sundog now speaks German, Spanish, French, Italian, Brazilian
Portuguese and Swedish beside English, chosen from your session's
language; the translations are machine-assisted, and corrections are
welcome. Sundog now draws its text in the font chosen in COSMIC Settings
and measures each text in that font, so the panel and the popup fit any
system font; before, some boxes and line heights assumed the default
font. The README now describes every feature of Sundog. Every dependency
is updated: libcosmic, every Rust crate, the Rust toolchain (1.98.1), the
Flatpak runtime and the GitHub Actions of CI; the runtime stays on 25.08,
the newest that the COSMIC BaseApp has. A release now builds Sundog once,
in the release profile, and uses that build again. Smaller issues left
open at 0.4.0 are fixed, most of them in comments, tests and the README.

Fixes: a screen reader now hears the name of each hour of the hours card
and the name of the crossed-out bell of a place without alerts. Space on
the focused bell now opens its tooltip, as Enter does. The note of the
bell now breaks a word too long for its line and stays within the popup.
The tooltip of the panel button no longer opens over the popup when its
delay ends after the popup has opened. An answer of the National Weather
Service about the area of a place now updates the source of its alerts
even when the forecast keeps its source, so the bell and its statement
follow at once. A pause in the checks of the alerts is no longer dropped
by a poll that comes while the alerts are being fetched; before, the next
check of the alerts could come later than its interval.

Tests: the three tests that 0.4.0 skipped when the tests ran as root, in
the CI check, run again with no skip, and pass as root and as a normal
user. They are
each_write_and_removal_moves_the_number_of_the_last_change_on_disk,
a_folder_that_cannot_be_written_keeps_every_entry_with_a_log_line and
a_folder_that_cannot_be_written_leaves_the_job_its_answers.

Files and formats: no new file and no new setting. The settings, the
cache and the alerts that were seen keep their files and their format.
The release has the bundle sundog-1.0.0.flatpak and the source archive
sundog-1.0.0-source.tar.gz.

Migration: none needed. The settings and the seen alerts of 0.4 are read
as they are. The language follows the session's language at the next
start of the applet.

Requested by: the maintainer, from daily use of 0.4.

Units: 42 minor, 9 patch, 42 none

## 0.4.0

What changed: opening the popup now stops the blink of the "!" of an
active alert on the panel icon. Each time the popup opens, every active
alert of the place counts as seen, and so does an alert that arrives while
the popup stays open; before, the mark kept blinking until the alert's card
was expanded. When the National Weather Service updates or replaces an
alert, the update counts as a new alert and blinks again until the popup
is opened. The tooltip of the panel button changes nothing. When the strip
of the next 24 hours scrolls sideways, its scroll bar now has a row of its
own under the hours and no longer draws over their chance of
precipitation. To make room for it, the popup may now be up to 816 px
high, so that the forecast page of a place with no alert still fits with
no scroll. Inside, the logic of the panel and the popup now keeps its
state in 22 explicit state machines, each with one type for its states and
one function for its changes, and tests of every change it allows and
every change it refuses; a user sees no change from this beyond the fixes
below.

Fixes: each frame of the alert blink now shows for its whole period;
before, at a blink every 1 s, a frame could show up to a second early or
stay for 2 s. A place outside the area of the National Weather Service no
longer makes every other place wait up to a day before Sundog checks the
area of a new place; only a wait that the service itself asks for holds
those checks back. After such a wait, Sundog asks again as soon as the
wait ends, not one retry later. An answer of the National Weather Service
is now kept fresh for at most one day, whatever lifetime it names; before,
a long lifetime could keep a forecast for days, or for good. The wait that
Open-Meteo asks for already had the same one-day cap. An alert card hidden
behind the line "and 2 more alerts" can no longer come back expanded, with
a statement that was never opened, after a press on that line.

Skipped tests: the CI check, the job check of the workflow ci, runs the
tests as root, and root writes past the mode bits of a folder. So three
tests that make a folder unwritable with mode 0500 now skip themselves
when such a folder takes a new file, with a line on stderr; they still
run for a normal user. They are
each_write_and_removal_moves_the_number_of_the_last_change_on_disk,
a_folder_that_cannot_be_written_keeps_every_entry_with_a_log_line and
a_folder_that_cannot_be_written_leaves_the_job_its_answers.

Files and formats: no new file and no new setting. The settings and the
alerts that were seen keep their files and their format. The release has
the bundle sundog-0.4.0.flatpak and the source archive
sundog-0.4.0-source.tar.gz.

Migration: none needed. The settings and the seen alerts of 0.3 are read
as they are.

Requested by: the maintainer, from daily use of 0.3.

Units: 13 minor, 4 patch, 59 none

## 0.3.0

What changed: a press on a day of the 5-day card, which opens its text
forecast under the row, now also scrolls the popup at once by just enough
to show the whole text; when the text is taller than the popup, its top
goes to the top of the view. The popup does not move when the text is
already in view, never scrolls up, and stays where it is for a second
press on the same day, for "Back to now" and for an alert card. The "!"
of an active alert on the panel icon now blinks every 2 seconds by
default, instead of every 5. The setting "Alert mark on the panel"
chooses the pace: "Blink every 1 s" to "Blink every 5 s", "Steady (no
blink)" or "Off". The settings page and the About page no longer show the
alerts at their top; the alerts stay on the main page of the popup. The
chip of an alert now says what its level measures, for example
"Severity: Moderate", in the same colours as before. The panel button no
longer shows a resize pointer at its top, side or bottom edge, and a
press anywhere on the button opens the popup; before, a press where that
pointer showed did nothing. The popup shows no resize pointer either.
Where a place gets no alerts, Enter on the focused crossed-out bell now
keeps its note open until a second Enter, and the words of the note take
the text colour of the card, so that they read well in the light and the
dark theme.

Files and formats: the setting alert_mark in the settings folder
~/.config/cosmic/io.github.elalonde.sundog/v1/ takes the new values
Blink(1) to Blink(5), the seconds between two changes of the mark, and
its default is now Blink(2). The value SlowBlink of 0.2 is no longer
written. The release has the bundle sundog-0.3.0.flatpak and the source
archive sundog-0.3.0-source.tar.gz.

Migration: none needed. The settings of 0.2 are read as they are, since
the settings folder keeps its version 1. A mark set to slow blink in 0.2
now blinks every 2 seconds, the new default; Steady and Off keep their
meaning. A pace chosen in 0.3 reads in 0.2 as no choice, so that 0.2
blinks slowly.

Requested by: the maintainer, from daily use of 0.2.

Units: 10 minor, 6 patch, 24 none

## 0.2.0

What changed: the applet is now named Sundog in Add applet and in COSMIC
Settings, with the sun pup as its app icon. Each place now takes its
forecast from one of two sources, the National Weather Service or
Open-Meteo, chosen in a drop-down in its row of My places: Default gives a
place in the United States the forecast of the National Weather Service and
a place elsewhere that of Open-Meteo, and the setting "New places use"
chooses where a newly added place starts. The panel and the popup use
Sundog's own icons, one for each kind of weather that either source
reports, graupel, drizzle, snow showers, snow grains and hail among them,
in a light and a dark version; weather of two kinds, such as snow and
sleet, shows both. The panel draws its icon larger than before. The icon
of the current conditions follows the time of day at the place, with a
sunrise, a day, a sunset and a night version; at night a clear or partly
cloudy sky shows the moon in its phase while the moon is above the horizon,
with stars on a clear night and clouds over part of the moon on a partly
cloudy one. The times of the sun and the phase of the moon are computed on
the device, with no request. The tooltip gives a brief forecast that names
what the icon shows, the temperature and the next period. An active alert
now puts a "!" in the colour of its level in the corner of the panel icon,
which by default blinks slowly, every 5 seconds, until the alert's full
statement has been opened, and blinks again when the National Weather
Service updates or replaces the alert; the opened alerts are kept across a
restart. The new setting "Alert mark on the panel" chooses a slow blink, a
steady mark or none. Open-Meteo has no alerts: a place that gets none shows
a crossed-out bell beside its name, which says so, and where to find
warnings instead, on a hover or a press, and the switch "Show US NWS alerts
with other weather sources" chooses whether a place in the United States
whose source is Open-Meteo still gets the alerts of the National Weather
Service. The popup now shows, from the top, the alerts, each as a card with
one line that says what it is, which a press opens in place to its full
statement; the current conditions; a card of the next 24 hours; and a card
of 5 days with icon, high and low, where each icon names its weather in a
tooltip and a press on a day shows its hours in the card above and its text
forecast under the row. When the weather service cannot be reached, the
warning says "Unable to reach the weather service since" and the time of
the last good answer. The popup ends with two buttons, Settings and About
Sundog. The settings page holds My places, to add, remove and choose the
current place, and typed coordinates also take the forms 48.26°N 113.91°W,
48.26N 113.91W and 48.26, -113.91. The unit, the clock and the decimal mark
start at System settings and follow COSMIC Settings until a value is
chosen. Restore Defaults, on the settings page, asks first, then
sets every setting back to its default and empties My places. The About
page names the version, each source of the data with the places it is in
use for and its state, and the links of the project, and copies these
details on request.

Files and formats: the settings folder
~/.config/cosmic/io.github.elalonde.sundog/v1/ has the new files places,
for My places, clock, decimal_mark, alert_mark, new_place_source and
alerts_with_other_sources, and unit takes the new value System, which is
now its default. An entry of places can carry the fields source, the
place's weather source, and area, whether the place is inside the area of
the National Weather Service. The applet keeps the alerts whose statement
was opened in viewed-alerts.json, in its cache folder beside the saved
answers, and it can be removed at any time; the alerts then blink again.
The release adds the AppStream metainfo file
io.github.elalonde.sundog.metainfo.xml, with which a software centre lists
the applet under its name, and the bundle sundog-0.2.0.flatpak and the
source archive sundog-0.2.0-source.tar.gz.

Migration: none needed. The settings of 0.1 are read as they are, since the
settings folder keeps its version 1; a setting that 0.1 never wrote now
starts at its new default, so a unit that was never chosen follows COSMIC
Settings, and each place starts at the source Default.

Requested by: the maintainer, from his look at 0.1 and at the first build
of 0.2.

Units: 45 minor, 16 patch, 85 none

## 0.1.0

What changed: the first release of Sundog, a weather applet for the COSMIC
panel, for places in the United States. The panel shows the current
temperature and an icon for the current weather of one place, with a mark
when the data is too old to trust, and a tooltip with the age of the data.
When the National Weather Service has an active alert for the place, the
panel shows a mark in the colour of the alert's level, and the tooltip
names the alert. A click opens a popup with the active alerts first, each
with its level, its start and end and its full text on request, then the
current conditions with the feels-like temperature, wind, humidity, chance
of rain and snow, the next 24 hours and the next 7 days. A settings page in
the popup sets the place, by name through the Open-Meteo geocoder or by
coordinates, the unit, Celsius or Fahrenheit, and how often the forecast is
fetched. The applet keeps the last forecast and alert answers on disk, shows
them at once after a restart, and recovers by itself after a suspend or the
loss of the network; nothing it does waits on the panel. The forecast and
the alerts come through a provider layer, so that another weather service
can be added later. The applet is installed as a Flatpak bundle.

Files and formats: the settings are files in
~/.config/cosmic/io.github.elalonde.sundog/v1/, one file per setting, which
the settings page writes. The saved forecast and alert answers are in the
applet's own cache folder, io.github.elalonde.sundog under the cache folder
of the user or of the Flatpak app, and can be removed at any time. The
release has the bundle sundog-0.1.0.flatpak, the source archive
sundog-0.1.0-source.tar.gz, which holds every crate it is built from and
builds with no network, and the files LICENSE, THIRD-PARTY-NOTICES and
SOURCE-OFFER.

Migration: none; this is the first release.

Requested by: the maintainer, as the first version of the applet.

Units: 17 minor, 5 patch, 29 none
