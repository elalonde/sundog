# Sundog

[![CI](https://github.com/elalonde/sundog/actions/workflows/ci.yml/badge.svg?branch=master)](https://github.com/elalonde/sundog/actions/workflows/ci.yml)

![The Sundog app icon: a yellow sun with short rays, a puppy's face and floppy brown ears](data/icons/hicolor/scalable/apps/io.github.elalonde.sundog.svg)

Sundog is a weather applet for the COSMIC panel. It shows the current
temperature and conditions on the panel. Clicking it opens the forecast:

![The Sundog popup for Denver, Colorado: 36°F and clear with tiles for the current conditions, then the next 24 hours, the next 5 days, and the Settings and About Sundog buttons](docs/screenshots/popup.png)

- The weather icon on the panel follows the time of day, with the moon in
  its phase on a clear night. Its tooltip gives a short forecast and the
  age of the data.
- The popup shows the current conditions, the next 24 hours and the next 5
  days. Click an hour or a day to read its forecast in words.
- Weather alerts for places in the United States appear as cards in the
  popup and as a `!` on the panel icon. The `!` blinks until you open the
  popup. A setting changes how fast it blinks, holds it steady or turns it
  off.
- Sundog has two weather sources: the US National Weather Service for the
  United States, and Open-Meteo for anywhere in the world. A US place can
  use either one.
- On the settings page you save up to 10 places, found by name or typed as
  coordinates. You also choose the units, the clock, the decimal mark and
  how often Sundog refreshes.
- When you are offline, Sundog shows the forecast it saved last and tells
  you how old it is.
- The About page shows the version and the state of the data sources, and
  copies them for a bug report.
- Sundog follows COSMIC's light or dark theme and uses the font you set
  there.
- The interface comes in seven languages.

## Install

Open COSMIC Store, search for Sundog and install it. To do the same from a
terminal:

```
flatpak remote-add --if-not-exists --user cosmic https://apt.pop-os.org/cosmic/cosmic.flatpakrepo
flatpak install --user cosmic io.github.elalonde.sundog
```

The [release page](https://github.com/elalonde/sundog/releases) has a bundle
for x86_64. A new version can appear there before it reaches COSMIC Store.
Download `sundog-<version>.flatpak` and install it for your account:

```
flatpak install --user sundog-<version>.flatpak
```

Flatpak fetches the runtime that Sundog needs from Flathub.

A bundle that you build yourself with `make flatpak` installs the same way:

```
flatpak install --user target/flatpak/sundog.flatpak
```

To remove Sundog:

```
flatpak uninstall --user io.github.elalonde.sundog
```

The release page also has a Debian package for Pop!_OS 24.04 and newer on
amd64 (x86_64): `cosmic-ext-applet-sundog_<version>_amd64.deb`. It
installs Sundog for every account on the computer, where the Flatpak
installs it for your account only. In the folder where you downloaded it,
run:

```
sudo apt install ./cosmic-ext-applet-sundog_<version>_amd64.deb
```

The command also installs the libraries that Sundog needs. To remove the
package:

```
sudo apt remove cosmic-ext-applet-sundog
```

COSMIC Store keeps the Flatpak that it installed up to date. The package
gets no automatic updates, because it does not come from an apt archive.
To move to a new release, download its file and run the same
`sudo apt install` command.

Install either the package or the Flatpak, not both. They read the same
settings, so your places and choices stay when you switch. To switch,
remove one and install the other.

## Add Sundog to the panel

1. Open COSMIC Settings and go to Desktop, then Panel.
2. Choose Configure panel applets, then Add applet.
3. Pick Sundog from the list. A search for "weather" finds it too.

Sundog starts with no place, so the panel shows `--°F` and a cloud with a
question mark. Click it, press `Settings` and add a place as shown under
[Settings](#settings).

## The panel icon

The panel shows the temperature next to an icon for the current weather.
The icons are Sundog's own, in a light and a dark version, and they are
the same for both weather sources.

The icon follows the time of day at the place: sunrise, day, sunset and
night. On a clear or partly cloudy night it shows the moon in its current
phase while the moon is up. Sundog calculates sunrise, sunset and the moon
on your computer, from the place and the clock.

Hover over the icon for its tooltip:

```
Denver, CO
Clear, full moon
28°F, feels like 21°F
Tuesday: Mostly clear, high 52°F
Updated 5 min ago
```

The last line says how old the data is.

Before the first forecast arrives, the panel shows `--°F` (or `--°C`) and
the tooltip says `Waiting for the forecast`. With no place set, the tooltip
says `No place set`.

Click anywhere on the panel button to open the popup.

## Alerts

![The Sundog popup for Denver with a Winter Storm Warning card above the current conditions, and a red alert mark on the panel icon](docs/screenshots/alerts.png)

For a place in the United States, Sundog shows active alerts from the US
National Weather Service: warnings, watches, advisories and statements. It
checks for alerts whenever it refreshes the forecast.

Alerts appear as cards at the top of the forecast page. A card shows the
alert's title, a label such as `Severity: Severe`, one line on what the
alert is about, and when it starts and ends. Press
`Show the full NWS statement` to read the whole statement inside the card.
The popup shows the first two alerts. With more, press the line under
them, such as `and 2 more alerts`, to show the rest.

When Sundog cannot refresh the alerts, a line that starts with
`Alerts could not be updated` says why. Sundog keeps showing the alerts it
has until they end.

While an alert is active, the panel icon carries a `!` in the colour of the
most serious alert. It is red for an extreme or severe alert, amber for a
moderate one, and grey for a minor or unknown one.

A new alert makes the panel icon blink between the weather icon and a
large `!` until the popup is opened. After that, a small `!` badge stays
in the corner of the weather icon while the alert lasts. A new or updated
alert starts the blink again.

The panel icon's tooltip adds the first alert's title and how many more
are active, such as `Winter Storm Warning and 2 more`.

On the settings page, under `Alerts`, `Alert mark on the panel` sets how
the mark shows: `Blink every 1 s` up to `Blink every 5 s`,
`Steady (no blink)` or `Off`. The default is `Blink every 2 s`. With
`Steady (no blink)`, the icon shows the small badge from the start.

`Alert icon` sets what the blink shows: `Large "!"`, the default, or
`Small badge`, which blinks the small badge instead. A picture next to
each choice shows the icon. The setting is used only while the alert mark
blinks.

Open-Meteo has no alerts. A place in the United States that uses
Open-Meteo still gets its alerts from the US National Weather Service
while `Show US NWS alerts with other weather sources` is on. The switch is
on the settings page under `Alerts`, and it is on by default.

A place that cannot get alerts shows a crossed-out bell at the top of the
popup. Hover over the bell to read `Alerts are not supported by Open-Meteo.`
and what to do: follow your national weather service, or turn the switch
back on for a US place. The last line of the panel icon's tooltip says the
same, and the panel shows no mark.

## Weather sources

Sundog has two weather sources. The US National Weather Service gives the
forecast and the alerts for places in the United States and its
territories. Open-Meteo gives the forecast for any place in the world, with
no alerts.

Each place in `My places` has its own source. Choose it from the list in
the place's row: `Default`, `US National Weather Service` or `Open-Meteo`.
`Default` uses the National Weather Service for a place in the United
States and Open-Meteo for a place anywhere else.

`New places use`, in the `Add a place` card, sets the source of the places
you add later.

## Settings

![The Sundog settings page with the empty My places list, the Add a place card with its search and coordinates fields, and the Units and formats items](docs/screenshots/settings.png)

Open the popup and press `Settings`. A change applies as soon as you make
it. `Back` returns to the forecast.

### My places

`My places` holds up to 10 places. The panel and the popup show one of
them, the current place. Click a place to make it current, or click its
bin to remove it.

### Add a place

In the `Add a place` card, type a town in the search field, press `Search`
and pick a result. Or type coordinates in the `Latitude, longitude` field
and press `Add`. The new place joins `My places` and becomes the current
place.

These examples work as typed:

| Field | Form | Type this | You get |
| --- | --- | --- | --- |
| Search | a town name | `Denver` | first result `Denver, Colorado, United States` |
| Search | a US town with its state | `Leadville, CO` | first result `Leadville, Colorado, United States` |
| Search | a town outside the US | `Paris` | first result `Paris, Île-de-France Region, France` |
| Search | a name with accents | `Zürich` | first result `Zurich, Canton of Zurich, Switzerland` |
| Coordinates | decimals with a comma | `39.74, -104.99` | the place `39.74, -104.99` |
| Coordinates | decimals with a space | `39.74 -104.99` | the place `39.74, -104.99` |
| Coordinates | degree signs | `48.26°, -113.91°` | the place `48.26, -113.91` |
| Coordinates | hemisphere letters | `48.26°N 113.91°W` | the place `48.26, -113.91` |
| Coordinates | south and east | `33.87S 151.21E` | the place `-33.87, 151.21` |

Type the latitude first. South and west are negative numbers, or the
letters S and W.

A place that you add by coordinates shows them as its title, such as
`39.74, -104.99`, with `Typed coordinates` under it. Once the first
forecast arrives, a nearby town's name becomes its title.

### Units and formats

`Units and formats` has three items. They start at `System settings`,
which follows COSMIC Settings until you choose a value. The entry shows
the value it takes now, such as `System settings · °F, mph, in`.

| Item | Choices | What `System settings` uses |
| --- | --- | --- |
| `Units` | `System settings`, `°F, mph, in`, `°C, km/h, cm` | °F when your region is the United States, °C elsewhere |
| `Clock` | `System settings`, `12-hour (6:10 PM)`, `24-hour (18:10)` | the `24-hour time` switch of COSMIC's panel clock |
| `Decimal mark` | `System settings`, `0.6`, `0,6` | your region's number format |

Sundog uses the decimal mark in rain and snow amounts. If you change your
region in COSMIC Settings, Sundog follows after your next login.

### Refresh and defaults

`Refresh every` sets how often Sundog asks for a new forecast: `5 min`,
`10 min`, `15 min`, `30 min`, `1 h` or `2 h`. The default is 15 minutes.

`Restore Defaults` puts every setting back to its default and empties
`My places`. Sundog asks first, since this cannot be undone.

The settings page saves your settings in
`~/.config/cosmic/io.github.elalonde.sundog/v1/`.

## Offline and old data

Sundog saves the forecast and the alerts it receives. When it starts, it
shows the saved data for the current place at once, before it asks for
anything new.

When Sundog cannot reach the weather service, the popup says
`Unable to reach the weather service since` and the time. The panel
icon's tooltip says what failed.

When the data gets too old to trust, the panel adds its age after the
temperature, such as `72°F · 3h`. The popup then says how old it is, such
as `Out of date, updated 3 h ago`.

Sundog refreshes as often as `Refresh every` says, and at once when your
computer wakes from suspend. When a refresh fails, it tries again and
waits longer after each failure. Once the network is back, the panel is
current again within 15 minutes.

## Theme and font

The panel icon and the popup follow COSMIC's light or dark theme.

The text uses the font you chose in COSMIC Settings. Sundog ships no font
of its own and sizes the panel and the popup to fit yours.

## Languages

Sundog comes in English, German, Spanish, French, Italian, Brazilian
Portuguese (`pt-BR`) and Swedish. It uses your session's language when it
starts, and English when it has no translation for it. If you change the
language, Sundog follows the next time it starts.

The units follow `Units and formats`, not the language. Sundog does not
translate what the weather services send, such as alert statements. The
place search returns names in your language when the search service has
them, so its results can differ from the English examples under
[Settings](#settings).

The translations are machine-assisted, and corrections are welcome. To add
a language, add the file `i18n/<tag>/sundog.ftl`, where `<tag>` is a
language tag such as `nl`, and translate the messages in
`i18n/en/sundog.ftl`. The build picks up the new file without a code
change.

## Build

You need Rust, git, make, a C compiler, python3, pkg-config, the
xkbcommon development files and AppStream. The tests also need the fonts
DejaVu Sans and Andika. Rustup installs the Rust version named in
`rust-toolchain.toml`. On Debian:

```
apt install build-essential git python3 pkg-config libxkbcommon-dev \
    appstream fonts-dejavu-core fonts-sil-andika
```

Then build and test:

```
CI=true make check
```

`make check` verifies the formatting, runs Clippy and the tests, checks the
licences and lints the comments and docs. The first build compiles
libcosmic and takes about ten minutes. Without `CI=true`, the lint also
looks for a word list that only the maintainers have, and fails in a clone
of your own. The CI runs the same command.

`make flatpak` builds the Flatpak bundle and needs `flatpak` and
`flatpak-builder`. On its first run it downloads the runtimes from Flathub
into its own Flatpak installation and leaves yours alone. Everything it
builds goes under `target/flatpak/`. The bundle is
`target/flatpak/sundog.flatpak`.

The build and test tools keep their large state, the Flatpak runtimes and
the scratch folders of the sway check, in the folder that
`SUNDOG_CACHE_DIR` names; if you don't set it, they use
`${XDG_CACHE_HOME:-$HOME/.cache}/sundog-build`.

A release uses four more targets:

- `make version-bump VERSION=X.Y.Z` sets the version in `Cargo.toml`,
  `Cargo.lock` and `VERSION`. For a version with no suffix such as `-dev`,
  it also writes the release and its date into the metainfo file.
- `make package` builds the bundle and copies it to
  `dist/sundog-<version>.flatpak`, then writes the Debian package into
  `dist/` too. It needs `dpkg-deb`, which Debian and Ubuntu ship in the
  package `dpkg`.
- `make package-check` installs that copy and starts it in a headless sway
  session. Then it unpacks the Debian package, checks its files, their
  owners and modes and its control file, and starts the unpacked program
  in a headless sway session too. `make flatpak` runs both of these
  targets.
- `make source-archive` writes `dist/sundog-<version>-source.tar.gz`, which
  holds the source and every crate it builds from.

Each release publishes the source archive `sundog-<version>-source.tar.gz`
next to the bundle. It needs no network: unpack it and run `make` in its
top folder to build and test it.

## Testing

The tests in `make check` run on recorded responses from the weather
services and never go online.

`make sway-check` starts a headless sway session and runs Sundog in it
once for each case below. It needs `sway`. A run passes when the applet
stays up for at least 10 seconds and shows its window without a frame.

- Sundog as it starts in the panel.
- `SUNDOG_OPEN=popup`, `SUNDOG_OPEN=settings` and `SUNDOG_OPEN=about`. The
  popup must open on that page and be drawn.
- One run `lang-<tag>` for each shipped translation. It repeats the popup
  run with `LC_ALL` set to that language, and fails when a label is cut
  off.
- The edge run, last. It clicks the panel button at the middle of each of
  its four edges, and the popup must open every time. A window with a
  resize border would take those clicks as a resize.

Then `tools/sway-check.sh --from-disk` starts Sundog on saved responses.
With a saved Denver forecast, the panel must show the saved temperature
before any request. With a saved severe alert, the mark must blink. With
the popup open, the alert must come first and the mark must be steady.

Finally, `tests/sway-check-test.sh` tests the check itself. The check must
fail for an applet that exits at start, shows no window, ignores
`SUNDOG_OPEN` or breaks any other condition of the runs.

Each run uses new, empty folders, so the check reads none of your settings
and sends no request to the weather services.

`SUNDOG_OPEN` is a test aid, since a headless sway session has no pointer
to click with. Set it to `popup`, `settings` or `about`, and Sundog opens
the popup on that page once its panel window shows. Sundog ignores any
other value.

`make flatpak` repeats these runs through `flatpak run`, the ones on saved
responses too, and passes `SUNDOG_OPEN` as an `--env=` option. It skips
the edge run, since the pointer helper it needs is not in the bundle.

`make lang-fit` checks that no shipped translation cuts off a label at the
popup's narrowest width. A half-finished translation can fail it, so it is
not part of `make check`.

`make check-de` runs `make check` under the German locale `de_DE.UTF-8`,
set once through `LANG` and once through `LC_ALL`. It catches a test that
expects English text without selecting English first. You need that
locale installed.

`make screenshots` regenerates two of the three screenshots in this README,
`docs/screenshots/settings.png` and `docs/screenshots/alerts.png`. It runs
Sundog in its own headless sway session on recorded responses, and needs
the capture program `grim`. The first screenshot,
`docs/screenshots/popup.png`, was cut by hand from a real COSMIC desktop;
replace it by hand when the popup changes.

## Credits

For a place that uses Open-Meteo, the forecast is
[weather data by Open-Meteo.com](https://open-meteo.com/), licensed under
[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). Sundog converts
the units and rounds the values. Open-Meteo lists the weather models and
services behind its data at
[open-meteo.com/en/licence](https://open-meteo.com/en/licence). Sundog is
free and uses Open-Meteo's free API, which is for non-commercial use.

For a place that uses the US National Weather Service, the forecast and
the alerts come from the
[National Weather Service](https://www.weather.gov/).

The place search uses the
[Open-Meteo geocoding API](https://open-meteo.com/), with location data
from [GeoNames](https://www.geonames.org/) under
[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).

Sundog shows these credits too. The settings page credits the place
search and GeoNames under the search field. The popup credits Open-Meteo
under the current conditions of a place that uses it. The About page lists
all the data sources.

## Licence

Sundog is released under the MIT licence. Its text is in `LICENSE`.
`THIRD-PARTY.md` lists the licences of the libraries that Sundog is built
from, then the data credits and the text of CC BY 4.0.
`THIRD-PARTY-NOTICES` is a copy of it, under the name that a release
publishes. `SOURCE-OFFER` says where to get those libraries' source. The
bundle carries `LICENSE`, `THIRD-PARTY.md`, `THIRD-PARTY-NOTICES` and
`SOURCE-OFFER` in `/app/share/licenses/io.github.elalonde.sundog/`.
