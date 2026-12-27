SHELL := /bin/bash

# The Rust version that rust-toolchain.toml names; deps checks that rustc in
# this tree is that version, so that a build never silently uses another one.
RUST_VERSION := 1.98.1

# The tests must never reach the network. Pointing every proxy variable at a
# closed local port makes any request that slips past the recorded answers
# fail at once, since the HTTP client honours these variables.
NO_NETWORK := HTTP_PROXY=http://127.0.0.1:9 HTTPS_PROXY=http://127.0.0.1:9 \
	ALL_PROXY=http://127.0.0.1:9 NO_PROXY=

.DEFAULT_GOAL := check
.NOTPARALLEL:
.PHONY: check deps hook fmt clippy test licences comment-lint catalog-report build sway-check flatpak \
	version-bump package package-check source-archive check-de lang-fit screenshots

check: deps hook fmt clippy test licences comment-lint catalog-report

# The whole check under a German locale, once named by LANG alone and once by
# LC_ALL, so that a test that compares a text with English but forgets to
# choose English first fails here, and so that the locale is shown to change
# no number. Every other locale variable is removed first: one left over from
# the account, such as LC_MESSAGES or LANGUAGE, would choose the language
# instead and the run would not be German at all. A host without the locale
# would quietly run in the C locale, so its absence stops the target.
DE_LOCALE := de_DE.UTF-8
NO_LOCALE := unset LANGUAGE LANG $$(compgen -e | grep '^LC_');

check-de:
	@locale -a | grep -qix 'de_DE\.utf-\?8' || \
		{ echo "make: the locale $(DE_LOCALE) is not installed" >&2; exit 1; }
	$(NO_LOCALE) LANG=$(DE_LOCALE) $(MAKE) check
	$(NO_LOCALE) LC_ALL=$(DE_LOCALE) $(MAKE) check

# Every tool is a required dependency: a missing one stops the check, so a
# green result always means every stage really ran. git is needed only in a
# clone: an unpacked source archive builds and checks without it.
deps:
	@for tool in python3 cargo rustc pkg-config $(if $(wildcard .git),git); do \
		command -v "$$tool" >/dev/null || { echo "make: $$tool is missing" >&2; exit 1; }; \
	done
	@rustc --version | grep -q '^rustc $(RUST_VERSION) ' || \
		{ echo "make: rustc is not $(RUST_VERSION): $$(rustc --version)" >&2; exit 1; }
	@cargo fmt --version >/dev/null 2>&1 || { echo "make: rustfmt is missing" >&2; exit 1; }
	@cargo clippy --version >/dev/null 2>&1 || { echo "make: clippy is missing" >&2; exit 1; }
	@pkg-config --exists xkbcommon || { echo "make: the library xkbcommon is missing" >&2; exit 1; }

# Setting the hooks path in this clone only also overrides any global one. A
# tree that is no clone, such as an unpacked source archive, has no commits to
# check, so the step says so and passes.
hook:
	@if [ -e .git ]; then \
		git config --local core.hooksPath hooks; \
	else \
		echo "make: not a git clone, so no commit hooks to install"; \
	fi

fmt:
	cargo fmt --check

clippy:
	cargo clippy --locked --all-targets -- -D warnings

test:
	$(NO_NETWORK) cargo test --locked

licences:
	python3 tools/licences.py

comment-lint:
	tools/comment-lint.sh

# One line on how complete each translated catalog is. It never fails: the
# applet shows English for whatever a translation lacks, so a contributor's
# unfinished catalog must not block the build.
catalog-report:
	tools/catalog-report.sh

build:
	cargo build --locked

# Whether the translations that ship fit the popup. Every page of the popup is
# laid out at its least width, 480 px, in both font families of the tests,
# with each message taking the widest text that any catalog gives it, and the
# target fails on each text that a translation cuts, naming its language and
# its message. It reads the shipped catalogs, which a contributor's unfinished
# translation may break, so it is no stage of check.
lang-fit:
	$(NO_NETWORK) cargo test --locked --bin cosmic-ext-applet-sundog -- \
		applet::fit_tests::no_shipped_translation_cuts_a_text_at_the_least_width \
		--exact --ignored

# The headless sway check, with no config and then with a saved forecast on
# disk, and then the test that the check itself fails for an applet that
# exits at start, never shows a window, or does not show the saved forecast.
# The check's run that presses the panel button at its edges needs the
# helper that gives the headless seat a pointer.
sway-check: build
	cargo build --locked --example virtual-pointer
	tools/sway-check.sh
	tools/sway-check.sh --from-disk
	tests/sway-check-test.sh

# Two of the three pictures of the README, docs/screenshots/settings.png and
# docs/screenshots/alerts.png, made again in a headless sway session from
# recorded answers. It needs the capture program grim. The third,
# docs/screenshots/popup.png, was cut by hand from a real COSMIC desktop and
# is replaced by hand. The pictures are committed, so the target is not part
# of check.
screenshots: build
	tools/screenshots.sh

# Set the version in Cargo.toml, Cargo.lock and VERSION at once, as in
# `make version-bump VERSION=0.2.0`. A release, a version with no label, is
# also written into the metainfo file with the date of the day. The tool
# refuses a version of another form.
version-bump:
	python3 tools/version-bump.py "$(VERSION)"

# The Flatpak bundle and the Debian package of a release. package builds the
# bundle and copies it into dist/ under the name of its version, then packs
# the program of that same build with the files of the tree into the Debian
# package in dist/. It first checks that dpkg-deb is there, so that a host
# without it fails at once and not after the long Flatpak build.
# package-check installs the bundle into the project's own Flatpak folder,
# checks that it holds the licence, the notices, the source offer, the
# metainfo file and the app icons as they are in the tree, and starts it in
# the headless sway through `flatpak run`; then it unpacks the Debian package,
# checks its files, its control file and the libraries its program needs,
# and starts that program in the headless sway too.
package:
	python3 tools/deb.py tools
	tools/flatpak.sh package
	python3 tools/deb.py package

package-check:
	tools/flatpak.sh check
	python3 tools/deb.py check

# The check of the release files: the bundle and the Debian package built,
# checked and started.
flatpak: package package-check

# The source archive of a release, dist/sundog-<version>-source.tar.gz, with
# every crate in it, so that it builds with no network.
source-archive:
	python3 tools/source-archive.py
