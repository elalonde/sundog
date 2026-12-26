#!/bin/bash
# Build the Flatpak bundle of the applet, or install it and run it in a
# headless sway through `flatpak run`. This finds a binary that does not start
# in the runtime, or a permission the applet needs and lacks, before the
# bundle goes to a desktop.
#
# usage: flatpak.sh package | check
#
# package builds the bundle target/flatpak/sundog.flatpak and copies it to
# dist/sundog-<version>.flatpak, with the version that the file VERSION holds;
# that copy is the file a release publishes. check installs the copy in dist/,
# makes sure that it holds the licence and the notices as they are in the
# tree, along with the source offer, the metainfo file and the app icons,
# and runs the applet from it in sway, once with no place and once with a
# saved forecast. It also makes sure that the bundle holds no program but
# the applet. make flatpak runs both.
#
# The runtimes and the installed bundle stay in the build cache folder, which
# SUNDOG_CACHE_DIR names and tools/cache-dir.sh chooses when it is not set, so
# the account's own Flatpak installation is never touched. The builder's
# state, the repo, the build folder and the bundle are under target/flatpak/
# of this tree, so that two builds from two clones, such as a release built
# from a fresh clone and one built by hand, never share the builder's
# downloads and caches, and cleaning target/ clears them. The cargo step of
# the build has network access to fetch the crates of Cargo.lock; the bundle
# is for a local install and not for Flathub, which builds offline.
#
# Exit 0 when the step passes; 1 with the reason otherwise.
set -euo pipefail

app_id=io.github.elalonde.sundog
flathub=https://dl.flathub.org/repo/flathub.flatpakrepo
root=$(realpath -- "$(dirname -- "${BASH_SOURCE[0]}")/..")
# Sets cache_root, the build cache folder.
source "$root/tools/cache-dir.sh"
out="$root/target/flatpak"
bundle="$out/sundog.flatpak"

fail() {
	echo "flatpak: $*" >&2
	exit 1
}

step=${1:-}
[[ $step == package || $step == check ]] || fail "usage: flatpak.sh package | check"

# The release file carries the version in its name, so that the bundles of
# two releases never share one.
version=$(<"$root/VERSION") || fail "the tree has no file VERSION"
[[ $version =~ ^[0-9A-Za-z.-]+$ ]] || fail "VERSION does not hold one version: $version"
release="$root/dist/sundog-$version.flatpak"

tools=(flatpak bwrap)
# Only the build of the bundle runs flatpak-builder, so a host without it
# can still check a bundle that was built elsewhere.
if [[ $step == package ]]; then
	tools+=(flatpak-builder)
fi
for tool in "${tools[@]}"; do
	command -v "$tool" >/dev/null || fail "$tool is missing"
done

# flatpak-builder and `flatpak run` both need a user namespace for their
# sandbox; a host without one cannot run this check at all, which is a
# different failure from a bundle that does not work. A missing user
# namespace is the usual cause, but not the only one, so bwrap's own
# message is printed as the reason.
sandbox=$(bwrap --unshare-user --ro-bind / / true 2>&1) ||
	fail "this host cannot start a Flatpak sandbox: ${sandbox:-bwrap gave no reason}"

export FLATPAK_USER_DIR="$cache_root/flatpak-user"
mkdir -p "$FLATPAK_USER_DIR" "$out"

if [[ $step == package ]]; then
	flatpak remote-add --user --if-not-exists flathub "$flathub"
	flatpak-builder --user --install-deps-from=flathub --force-clean \
		--state-dir="$out/state" --repo="$out/repo" \
		"$out/build" "$root/flatpak/$app_id.json"
	flatpak build-bundle --runtime-repo="$flathub" "$out/repo" "$bundle" "$app_id"
	mkdir -p "$root/dist"
	cp -- "$bundle" "$release"
	echo "flatpak: built $bundle and copied it to $release"
	exit 0
fi

[[ -f $release ]] || fail "$release is missing; make package builds it"

# A second install of the same app ID would refuse; --reinstall replaces the
# copy of an earlier run.
flatpak install --user --noninteractive --reinstall "$release"

# The bundle is a binary distribution of the libraries it is built from, so
# it has to carry their notices beside the applet's own licence, and the
# offer of the source of the code whose licence asks for one.
location=$(flatpak info --user --show-location "$app_id") ||
	fail "$app_id is not installed after the install"
share="$location/files/share"
for name in LICENSE THIRD-PARTY.md THIRD-PARTY-NOTICES SOURCE-OFFER; do
	cmp -s "$root/$name" "$share/licenses/$app_id/$name" ||
		fail "the bundle does not hold $name as it is in the tree"
done
echo "flatpak: the bundle holds LICENSE, THIRD-PARTY.md, THIRD-PARTY-NOTICES and SOURCE-OFFER"

# The COSMIC base app puts its build tool just into /app/bin, and the
# manifest's cleanup command removes it again. A bundle with any other
# program there ships a file that the applet never runs.
programs=$(ls -A -- "$location/files/bin") ||
	fail "the bundle has no folder bin"
[[ $programs == cosmic-ext-applet-sundog ]] ||
	fail "the bundle's bin folder holds more than the applet: ${programs//$'\n'/ }"

# The metainfo file lists the applet in a store, and the app icon shows it in
# COSMIC Settings; the bundle has to hold both as they are in the tree, the
# icon in each of its three sizes.
installed=("metainfo/$app_id.metainfo.xml")
for size in scalable 16x16 24x24; do
	installed+=("icons/hicolor/$size/apps/$app_id.svg")
done
for name in "${installed[@]}"; do
	case $name in
	metainfo/*) in_tree="data/$app_id.metainfo.xml" ;;
	*) in_tree="data/$name" ;;
	esac
	cmp -s "$root/$in_tree" "$share/$name" ||
		fail "the bundle does not hold share/$name as $in_tree is in the tree"
done
echo "flatpak: the bundle holds the metainfo file and the three app icons"

"$root/tools/sway-check.sh" --own-home flatpak run --user "$app_id"

# With the Denver place and its saved forecast in the app's own folders, the
# applet inside the sandbox has to read its settings and its cache files and
# show the saved temperature, which a run with no place never shows. The
# proxies that close every request are also passed into the sandbox by
# name, so that no request of the applet leaves the machine even if
# `flatpak run` drops them from the environment.
# Defines closed_proxies, the proxy settings that the sway check gives the
# applet outside a sandbox.
source "$root/tools/headless-sway.sh"
no_network=()
for setting in "${closed_proxies[@]}"; do
	no_network+=("--env=$setting")
done
"$root/tools/sway-check.sh" --own-home --from-disk \
	flatpak run --user "${no_network[@]}" "$app_id"
