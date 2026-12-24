#!/bin/bash
# Start the applet in a headless sway session and check that it stays up and
# shows its window. This finds an applet that crashes at start, or that never
# maps a window, on a machine that has no display.
#
# usage: sway-check.sh [--from-disk] [--own-home] [<command> [<argument> ...]]
#        sway-check.sh --edge-log <file>
#
# The second form starts nothing: it reads a log written with WAYLAND_DEBUG=1
# the way the edges run below reads the applet's log, and exits 1 with the
# reason when the log holds a resize request or a resize shape, else 0. The
# test of the check feeds it lines in each form of the Wayland library's log,
# which an applet with no resize border never writes.
#
# The command starts the applet; it is the debug binary of Cargo's target
# folder by default (CARGO_TARGET_DIR, else target/). Every
# folder that sway and the applet read or write is a new, empty folder under
# one new folder in the build cache folder, which SUNDOG_CACHE_DIR names and
# tools/cache-dir.sh chooses when it is not set. The new folder is removed at
# the end, so the run leaves nothing behind, and the applet sees no config:
# with no place set, it makes no request.
#
# The applet runs four times in the same sway, one after the other: as it
# starts in the panel, then with SUNDOG_OPEN=popup, SUNDOG_OPEN=settings and
# SUNDOG_OPEN=about, which open the popup by themselves on the forecast, the
# settings and the About page, since a headless sway has no pointer to press
# the button with. sway's window tree does not list popups, so those three
# runs pass only when the applet logs that the popup reached the screen on
# the page that was asked for. A command that
# starts with `flatpak run` gets the variable as its --env option, which
# sets it inside the sandbox whatever the caller's environment holds, and
# --die-with-parent, so that stopping one run also stops the applet inside
# the sandbox.
#
# Then the popup run is made again once for each translation that ships, each
# a folder of the catalog folder other than the English one, named by its
# tag, that holds the file sundog.ftl: the run named lang-<tag> sets
# LC_ALL to the folder's tag, with `_` in place of `-`, and SUNDOG_OPEN=popup.
# It passes as the popup run does. Opened by the start option, the applet lays
# the page out at the popup's least width and logs `text cut: <id>` for each
# text that the translation makes too long for it; such a line fails any run
# of the check. SWAY_CHECK_CATALOGS names another folder to read the tags
# from; the test of the check uses it to choose its runs.
#
# Last, with no place, the edges run presses the panel button at its edges.
# The window must have no resize border: inside one, the pointer takes a
# resize shape and a press becomes a request to resize the window, which the
# panel ignores, so a press near the edge of the button would open nothing.
# The seat of a headless sway has no pointer, so the check first starts the
# helper examples/virtual-pointer.rs, which gives the seat one, and moves and
# presses it with sway's seat cursor commands. For each edge in turn, top,
# left, right and bottom, the pointer moves to the centre of the window and
# then onto the outermost pixel at the middle of that edge, since the applet
# acts on motion and a pointer that only arrives at the edge would miss a
# border; it presses there, and the applet has to log that the popup was
# shown within 2 s. A press at the centre then closes the popup again. The
# applet runs with WAYLAND_DEBUG=1, and its log must hold no resize request
# of its window and no resize shape of the pointer. A command that starts
# with `flatpak run` skips this run: the helper is built in the source tree,
# not in the bundle, and the bundle holds the same window code.
#
# With --own-home, HOME is also a new, empty folder of the run. A Flatpak app
# keeps its data under ~/.var/app/ and not in the XDG folders, so without this
# a run through `flatpak run` would write into the account's home.
#
# With --from-disk, the config sets the Denver place and the cache folder
# holds the recorded Denver answers as saved cache files, ten minutes old.
# Every proxy variable points at a closed local port, so each request of the
# applet fails at once and none leaves the machine. The applet then has to
# log that it shows the saved temperature at start: the only forecast it can
# have is the one on disk. The cache folder also holds a saved alert answer
# with no alert, and the applet has to log that the panel shows no alert
# mark. A second run then sets a place in Dallas, whose saved alert answer
# holds one severe alert and for which no forecast is saved, and the applet
# has to log that the panel shows the alert mark blinking, by default
# between the panel's icon and a large red "!", since no alert has been read
# in a cache folder that holds no store of read alerts.
# The first two runs start as the applet does in the panel, with no popup.
# A third run starts with the same Dallas answers and SUNDOG_OPEN=popup: the
# popup has to log a body that starts with the alert section, and the mark
# has to be steady, since opening the popup marks every active alert as
# read. It runs last because it may write the store of read alerts, which
# the second run would otherwise find.
#
# Each run keeps the applet up for at least 10 s, and then reads the window
# tree and the log every 0.2 s until the window is visible with no frame and
# every line the run needs is in the log, for up to 30 s more. The window
# shows for a moment with a border sway has not settled yet, and a loaded
# machine or a sandbox makes the lines come late, so one reading at a fixed
# time would fail an applet that works. SWAY_CHECK_SETTLE_SECONDS replaces
# the 30 s; the test of the check sets it short for applets that are broken
# on purpose, which can only fail at the deadline.
#
# The standard error of each run goes to its own file in the check's folder.
# Exit 0 when every run passes: the applet still runs after the wait and its
# window is visible. Otherwise exit 1 with the name of the run, the reason
# and the last 20 lines of that run's file.
set -euo pipefail

app_id=io.github.elalonde.sundog
wait_seconds=10
settle_seconds=${SWAY_CHECK_SETTLE_SECONDS:-30}
here=$(dirname -- "$(realpath -- "${BASH_SOURCE[0]}")")
# The weather icons that the binary holds, as files of the source tree.
weather_icons="$here/../data/icons/weather"
# The catalog folder: one folder for each language, named by its tag.
catalogs=${SWAY_CHECK_CATALOGS:-$here/../i18n}

# The size in bytes of the weather icon file $1.
icon_size() {
	stat -c %s -- "$weather_icons/$1"
}

from_disk=
own_home=
edge_log=
while [ "$#" -gt 0 ]; do
	case "$1" in
	--from-disk) from_disk=1 ;;
	--own-home) own_home=1 ;;
	--edge-log)
		edge_log=${2:?--edge-log needs a file}
		shift
		;;
	*) break ;;
	esac
	shift
done
if [ "$#" -eq 0 ]; then
	# Cargo builds into CARGO_TARGET_DIR when it is set, so the binary is
	# looked for there first; a fixed target/ would run a stale build.
	set -- "${CARGO_TARGET_DIR:-$here/../target}/debug/cosmic-ext-applet-sundog"
fi
# The helper that gives the seat a pointer, built with
# `cargo build --example virtual-pointer`.
pointer_helper="${CARGO_TARGET_DIR:-$here/../target}/debug/examples/virtual-pointer"
edges=
if [ -z "$from_disk" ] && ! { [ "$1" = flatpak ] && [ "${2:-}" = run ]; }; then
	edges=1
fi

fail() {
	echo "sway-check: $*" >&2
	exit 1
}

# A run that fails: its name, the reason, and the end of its log.
fail_run() {
	local name=$1 log=$2
	shift 2
	{
		echo "sway-check: run $name: $*"
		echo "sway-check: the last 20 lines of $name's standard error:"
		tail -n 20 "$log"
		if [ -n "$window_facts" ]; then
			echo "sway-check: what sway knows of $name's window:"
			echo "$window_facts"
		fi
	} >&2
	exit 1
}

# Print why the Wayland log $1 shows a resize, or nothing when it does not:
# a resize request of the window, or a cursor shape of 18 to 29, the values
# of the cursor shape protocol for the arrows that point at an edge or a
# corner. Version 1.23 of the Wayland library names an object as
# `xdg_toplevel#12`, older versions as `xdg_toplevel@12`, so the mark between
# the interface and its number may be either, or missing. A pattern that
# needs one form would find nothing in a log of the other and pass an applet
# that asks for a resize.
resize_in_log() {
	local log=$1 line
	local resize_request='xdg_toplevel[#@]?[0-9]*\.resize\('
	local resize_shape='wp_cursor_shape_device_v1[#@]?[0-9]*\.set_shape\( *[0-9]+, *(1[89]|2[0-9]) *\)'
	if grep -qE -- "$resize_request" "$log"; then
		echo "the applet asked to resize its window"
		return
	fi
	line=$(grep -m 1 -oE -- "$resize_shape" "$log" || true)
	if [ -n "$line" ]; then
		echo "the pointer took a resize shape: ${line%%$'\n'*}"
	fi
}

if [ -n "$edge_log" ]; then
	[ -r "$edge_log" ] || fail "cannot read the log $edge_log"
	reason=$(resize_in_log "$edge_log")
	[ -z "$reason" ] || fail "the log shows a resize: $reason"
	exit 0
fi

for tool in sway swaymsg python3; do
	command -v "$tool" >/dev/null || fail "$tool is missing"
done
if [ -n "$edges" ] && [ ! -x "$pointer_helper" ]; then
	fail "the pointer helper is missing: $pointer_helper (cargo build --example virtual-pointer)"
fi
[[ $settle_seconds =~ ^[0-9]+$ ]] ||
	fail "SWAY_CHECK_SETTLE_SECONDS is not a number of seconds: $settle_seconds"

# Sets cache_root, the build cache folder, and makes the folder.
source "$here/cache-dir.sh"
base=$(mktemp -d "$cache_root/sway-check.XXXXXX")
sway_pid=
applet_pid=
pointer_pid=

# Stop every process and remove the folder however the script ends, so that
# a failed run does not leave a compositor running or files behind.
cleanup() {
	local pid
	for pid in "$applet_pid" "$pointer_pid" "$sway_pid"; do
		if [ -n "$pid" ] && kill -0 "$pid" 2>/dev/null; then
			stop "$pid"
		fi
	done
	rm -rf -- "$base"
}

# Whether the process runs still: an ended child that has not been waited
# for yet stays in the process table, and kill -0 still finds it there.
running() {
	local state
	state=$(ps -o stat= -p "$1" 2>/dev/null) || return 1
	[[ "$state" != Z* ]]
}

# Stop a child process and wait for it. A sway that is still starting when
# a run fails at once can miss the first signal and would keep a plain wait
# here, and the whole check, waiting for ever; so the signal is sent again
# every second, and after 10 s the process is killed.
stop() {
	local pid=$1 tenth
	kill "$pid" 2>/dev/null || true
	for tenth in $(seq 100); do
		running "$pid" || break
		[ $((tenth % 10)) -eq 0 ] && { kill "$pid" 2>/dev/null || true; }
		sleep 0.1
	done
	if running "$pid"; then
		kill -KILL "$pid" 2>/dev/null || true
	fi
	wait "$pid" 2>/dev/null || true
}
trap cleanup EXIT

# The runtime folder holds the sockets, and Wayland clients refuse one that
# others can read.
mkdir -m 700 "$base/runtime"
mkdir "$base/config" "$base/cache" "$base/state" "$base/data"
# Xwayland is not needed and is often not installed; turning it off keeps a
# missing binary out of the log.
#
# The applet's window floats from the moment it maps. Left to itself, sway
# floats a window only when its minimum size equals its maximum at its
# first frame. libcosmic fixes the window's size, minimum and maximum
# alike, when it first fits the window to the applet's content, and that
# now and then comes after the first frame is drawn: sway then tiles
# the window and keeps its own frame around it for good, although the
# applet asked for none. A floating window gets sway's frame only when it
# asks for one, so with this rule the check reads what the applet asked
# for and not the order of those two events. The panel does not tile its
# applets, so the order matters to this check alone.
{
	printf 'xwayland disable\n'
	printf 'for_window [app_id="%s"] floating enable\n' "$app_id"
} >"$base/sway.conf"

# The display and IPC variables of the caller's own session are removed, so
# that neither sway nor the applet can reach a compositor outside this run.
# The caller's session bus goes too: through it `flatpak run` would ask the
# caller's document portal for a folder under the caller's runtime folder,
# which the sandbox of this run cannot mount, and the applet would not start.
session=(
	env -u WAYLAND_DISPLAY -u WAYLAND_SOCKET -u DISPLAY -u SWAYSOCK -u I3SOCK
	-u DBUS_SESSION_BUS_ADDRESS -u SUNDOG_OPEN
	XDG_RUNTIME_DIR="$base/runtime"
	XDG_CONFIG_HOME="$base/config"
	XDG_CACHE_HOME="$base/cache"
	XDG_STATE_HOME="$base/state"
	XDG_DATA_HOME="$base/data"
)
if [ -n "$own_home" ]; then
	mkdir "$base/home"
	session+=(HOME="$base/home")
fi

"${session[@]}" WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman \
	sway -c "$base/sway.conf" >"$base/sway.log" 2>&1 &
sway_pid=$!

# sway names its Wayland socket and its IPC socket when it is ready; wait up to
# 10 s for both.
display=
ipc=
for _ in $(seq 100); do
	kill -0 "$sway_pid" 2>/dev/null || fail "sway exited at start: $(tail -n 3 "$base/sway.log")"
	display=$(find "$base/runtime" -maxdepth 1 -name 'wayland-*' ! -name '*.lock' -printf '%f\n' | head -n 1)
	ipc=$(find "$base/runtime" -maxdepth 1 -name 'sway-ipc.*.sock' | head -n 1)
	[ -n "$display" ] && [ -n "$ipc" ] && break
	sleep 0.1
done
if [ -z "$display" ] || [ -z "$ipc" ]; then
	fail "sway did not open its sockets within 10 s"
fi

settings="$base/config/cosmic/$app_id/v1"

# Set the place of the config and write a recorded alert answer for it as a
# saved cache file, ten minutes old, beside any cache files already there.
# Inside the Flatpak, the config and cache folders are the app's own under
# ~/.var/app/, not the caller's, so with a home of its own the same settings
# and files go there too.
seed_place() {
	local latitude=$1 longitude=$2 place=$3 alerts=$4
	mkdir -p "$settings"
	printf '%s' "$latitude" >"$settings/latitude"
	printf '%s' "$longitude" >"$settings/longitude"
	python3 "$here/seed-cache.py" "$base/cache/$app_id" nws "$place" 600 \
		"$here/../tests/data/alerts/live/$alerts.json" ||
		fail "the alert cache file could not be written"
	if [ -n "$own_home" ]; then
		local app_home="$base/home/.var/app/$app_id"
		mkdir -p "$app_home/config/cosmic/$app_id" "$app_home/cache"
		cp -r "$settings" "$app_home/config/cosmic/$app_id/"
		cp -r "$base/cache/$app_id" "$app_home/cache/"
	fi
}

applet_env=()
if [ -n "$from_disk" ]; then
	# The forecast and the alerts are written apart, since each set of
	# recorded answers is moved in time on its own, so that the newest
	# answer of each is ten minutes old.
	recorded="$here/../tests/data/nws/denver"
	python3 "$here/seed-cache.py" "$base/cache/$app_id" nws 39.74,-104.99 600 \
		"$recorded"/{points,forecast,hourly,griddata,stations,observation-kapa}.json ||
		fail "the cache files could not be written"
	seed_place 39.7392 -104.9903 39.74,-104.99 denver-none
	applet_env=(
		HTTP_PROXY=http://127.0.0.1:9 HTTPS_PROXY=http://127.0.0.1:9
		ALL_PROXY=http://127.0.0.1:9 http_proxy=http://127.0.0.1:9
		https_proxy=http://127.0.0.1:9 all_proxy=http://127.0.0.1:9 NO_PROXY= no_proxy=
	)
fi

command=("$@")

# Read the window tree and the run's log once. Set borders to the borders of
# the applet's visible windows, and lacking to the first thing the run still
# misses, or to nothing when the window and every line the run needs are
# there. The arguments are those of run, and the log's path.
borders=
lacking=
window_facts=
read_state() {
	local name=$1 page=$2 log=$3 tree
	borders=
	lacking=
	window_facts=
	if ! tree=$(swaymsg -s "$ipc" -t get_tree -r); then
		lacking="swaymsg could not read the window tree"
		return 0
	fi
	borders=$(python3 -c '
import json, sys
app_id = sys.argv[1]
def nodes(node):
    yield node
    for child in node.get("nodes", []) + node.get("floating_nodes", []):
        yield from nodes(child)
print(" ".join(n.get("border", "none") for n in nodes(json.load(sys.stdin))
               if n.get("app_id") == app_id and n.get("visible")))
' "$app_id" <<<"$tree")

	# The applet's window has to be visible and to have no frame: sway reports
	# the border "csd" for a window that draws its own decorations, which for
	# the applet means none. A window with a sway frame would not fit in the
	# panel.
	if [ -z "$borders" ]; then
		lacking="no visible window with app ID $app_id"
		return 0
	fi
	if [ "$borders" != csd ]; then
		lacking="the window of $app_id has the border \"$borders\", not \"csd\": it has a frame"
		# sway reports "csd" only for a floating window that asked to draw
		# its own decorations; a tiled window keeps sway's frame. The rule
		# in sway's config floats the applet's window, so a frame here means
		# that the applet asked for one, or that something tiled the window
		# after all. What sway knows of the window is printed when the run
		# fails for this reason: its type tells a floating window
		# ("floating_con") from a tiled one ("con").
		window_facts=$(python3 -c '
import json, sys
app_id = sys.argv[1]
def nodes(node):
    yield node
    for child in node.get("nodes", []) + node.get("floating_nodes", []):
        yield from nodes(child)
for n in nodes(json.load(sys.stdin)):
    if n.get("app_id") == app_id:
        keys = ("id", "type", "shell", "border", "visible", "rect", "geometry", "pid")
        print(json.dumps({k: n.get(k) for k in keys}))
' "$app_id" <<<"$tree")
		return 0
	fi

	# The popup is not in sway's tree, so the applet's own line tells that the
	# compositor showed it, on the page that the option asked for.
	if [ -n "$page" ]; then
		# The option `popup` names the forecast page; the others name their
		# page as the log line does.
		local shown=$page
		[ "$page" = popup ] && shown=forecast
		if ! grep -q "popup shown: $shown\$" "$log"; then
			lacking="the applet did not log that the popup was shown on the $shown page"
			return 0
		fi
	fi

	# With no config there is no place and no forecast, so the panel has to
	# show sundog's own icon for nothing to show, drawn from the bytes in the
	# binary, and never an icon of the theme. The applet logs each icon it
	# shows, with where it comes from and, for a built-in file, the number of
	# bytes the binary gives for it, which has to be the size of the file.
	case "$name" in
	plain | popup | settings | about | lang-*)
		if ! grep -q "panel icon: unknown.svg, built in, $(icon_size unknown.svg) bytes\$" "$log"; then
			lacking="the panel did not show the built-in unknown.svg"
			return 0
		fi
		if grep -q 'panel icon: .*, from the theme$' "$log"; then
			lacking="the panel showed an icon of the theme: $(grep 'panel icon: .*, from the theme$' "$log" | head -n 1)"
			return 0
		fi
		;;
	esac

	if [ "$name" = from-disk ]; then
		# The recorded Denver observation is -2 °C, which the panel shows as
		# 28°F. The line comes from the start-up read of the disk, which runs
		# before the first round, and so before any request.
		if ! grep -q 'at start the saved forecast shows 28°F$' "$log"; then
			lacking="the applet did not show the saved temperature at start"
			return 0
		fi
		# The first round follows that line and fails on the closed port as a
		# network error, which shows that its requests went nowhere.
		if ! awk '/at start the saved forecast shows/ { shown = 1 }
			shown && /round failed: network$/ { found = 1 }
			END { exit !found }' "$log"; then
			lacking="no round failed on the closed proxy port after the start"
			return 0
		fi
		# The saved forecast gives a weather icon, which depends on the time
		# of day, so any built-in weather file but the one for nothing to
		# show will do, with the bytes of that file.
		local icon file
		icon=$(grep -o 'panel icon: [a-z0-9-]*\.svg, built in, [0-9]* bytes$' "$log" |
			grep -v 'panel icon: unknown\.svg' | tail -n 1 || true)
		file=$(sed -E 's/^panel icon: ([^,]*),.*/\1/' <<<"$icon")
		if [ -z "$icon" ] || [ ! -f "$weather_icons/$file" ] ||
			[ "$icon" != "panel icon: $file, built in, $(icon_size "$file") bytes" ]; then
			lacking="the panel did not show a built-in weather file for the saved forecast"
			return 0
		fi
		# The saved Denver alert answer holds no alert.
		if ! grep -q 'at start the panel shows no alert mark$' "$log"; then
			lacking="the applet did not show the panel without an alert mark"
			return 0
		fi
	fi

	if [ "$name" = from-disk-alert ]; then
		# The saved Dallas alert answer holds one Freeze Warning, a severe
		# alert still active ten minutes after its answer, and no forecast
		# is saved for Dallas. No popup opens to read the alert, so the mark
		# has to blink on a panel with no forecast. The applet's line does
		# not say whether the blink shows the large "!" or the small badge.
		if ! grep -q 'at start the panel shows the alert mark: severe, #E5484D, blink$' "$log"; then
			lacking="the applet did not show the blinking alert mark of the saved alert"
			return 0
		fi
	fi

	if [ "$name" = from-disk-popup ]; then
		# The same saved Dallas alert, with the popup opened at start. Its
		# body has to start with the alert section and its one row, before
		# the text that says why there is no forecast.
		if ! grep -q 'popup body: Alerts (1 active), message$' "$log"; then
			lacking="the popup did not show the saved alert first in its body"
			return 0
		fi
		# Opening the popup marks the alert as read, as a press of the
		# panel button would, so the mark no longer blinks. The end of the
		# read of the saved answers and the open of the popup come in no
		# fixed order. When the open comes first, the line at start already
		# says steady; when the read ends first, that line says blink and
		# the open then logs the mark again, steady. Either line passes, and
		# an earlier line with blink is no failure.
		if ! grep -qE '(at start the panel shows|the open of the popup changes) the alert mark: severe, #E5484D, steady$' "$log"; then
			lacking="the applet did not show the alert mark steady once the popup was open"
			return 0
		fi
	fi
	return 0
}

# Fail the run when the applet has exited, with its exit code in the reason.
fail_if_exited() {
	local name=$1 log=$2 when=$3 status
	if ! kill -0 "$applet_pid" 2>/dev/null; then
		status=0
		wait "$applet_pid" || status=$?
		applet_pid=
		fail_run "$name" "$log" "the applet exited with code $status $when"
	fi
}

# Move the seat's pointer to the layout point $1,$2.
point_at() {
	swaymsg -s "$ipc" seat seat0 cursor set "$1" "$2" >/dev/null
}

# Press and release the primary button where the pointer is.
click() {
	swaymsg -s "$ipc" seat seat0 cursor press button1 >/dev/null
	sleep 0.1
	swaymsg -s "$ipc" seat seat0 cursor release button1 >/dev/null
}

# The number of lines of the log $1 that match the extended pattern $2.
count_lines() {
	grep -cE -- "$2" "$1" || true
}

# Press the panel button at the middle of each of its edges, with the
# applet's log in $1, and fail the edges run when a press opens no popup or
# the applet asks for a resize. The window's place and size come from sway's
# tree.
press_edges() {
	local log=$1 rect x y width height centre_x centre_y edge resize
	# The Wayland library writes each of its debug lines at once, but the
	# applet writes its own lines in parts, so a debug line can land between
	# the applet's text and the end of its line. The applet's line is found
	# by its text alone, and the plain run already checks the panel icon.
	local shown='popup shown: forecast'
	rect=$(swaymsg -s "$ipc" -t get_tree -r | python3 -c '
import json, sys
app_id = sys.argv[1]
def nodes(node):
    yield node
    for child in node.get("nodes", []) + node.get("floating_nodes", []):
        yield from nodes(child)
for n in nodes(json.load(sys.stdin)):
    if n.get("app_id") == app_id and n.get("visible"):
        r = n["rect"]
        print(r["x"], r["y"], r["width"], r["height"])
        break
' "$app_id") || true
	read -r x y width height <<<"$rect" || true
	if [ -z "${height:-}" ] || [ "$width" -lt 3 ] || [ "$height" -lt 3 ]; then
		fail_run edges "$log" "sway gave no usable rectangle of the window: \"$rect\""
	fi
	centre_x=$((x + width / 2))
	centre_y=$((y + height / 2))
	declare -A at=(
		[top]="$centre_x $y"
		[left]="$x $centre_y"
		[right]="$((x + width - 1)) $centre_y"
		[bottom]="$centre_x $((y + height - 1))"
	)
	for edge in top left right bottom; do
		local px py before after
		read -r px py <<<"${at[$edge]}"
		point_at "$centre_x" "$centre_y"
		sleep 0.3
		point_at "$px" "$py"
		sleep 0.3
		before=$(count_lines "$log" "$shown")
		click
		after=$before
		for _ in $(seq 20); do
			after=$(count_lines "$log" "$shown")
			[ "$after" -gt "$before" ] && break
			sleep 0.1
		done
		resize=$(resize_in_log "$log")
		if [ -n "$resize" ]; then
			fail_run edges "$log" "after the press at the $edge edge ($px,$py), $resize"
		fi
		if [ "$after" -le "$before" ]; then
			fail_run edges "$log" "the press at the $edge edge ($px,$py) did not open the popup within 2 s"
		fi
		# A press at the centre closes the popup, so that the next edge
		# press opens it again.
		point_at "$centre_x" "$centre_y"
		sleep 0.3
		click
		sleep 0.5
	done
	# The last press at the centre comes after the last look in the loop, so
	# the log is read once more for what that press made the applet send.
	resize=$(resize_in_log "$log")
	if [ -n "$resize" ]; then
		fail_run edges "$log" "after the last press at the centre, $resize"
	fi
}

# One run of the applet: start it, wait, check its window and its log, and
# stop it, so that the next run starts in the same sway with no window of
# this one left. The name is the run's name in messages and in the name of
# its log; the page is the value of SUNDOG_OPEN, or empty for none; the
# locale, when given, is the value of LC_ALL.
run() {
	local name=$1 page=$2 locale=${3:-}
	local log="$base/applet-$name.log"
	local start=("${command[@]}")
	local open_env=()
	if [ "${start[0]}" = flatpak ] && [ "${start[1]:-}" = run ]; then
		# Without --die-with-parent, stopping `flatpak run` leaves the applet
		# in its sandbox running, and its window would still be in the tree
		# when the next run looks for exactly one.
		local options=(--die-with-parent)
		[ -n "$page" ] && options+=("--env=SUNDOG_OPEN=$page")
		[ -n "$locale" ] && options+=("--env=LC_ALL=$locale")
		start=(flatpak run "${options[@]}" "${start[@]:2}")
	else
		[ -n "$page" ] && open_env+=(SUNDOG_OPEN="$page")
		[ -n "$locale" ] && open_env+=(LC_ALL="$locale")
	fi
	# The edges run reads the applet's Wayland requests from its log.
	if [ "$name" = edges ]; then
		open_env+=(WAYLAND_DEBUG=1)
	fi

	"${session[@]}" "${applet_env[@]}" "${open_env[@]}" WAYLAND_DISPLAY="$display" \
		"${start[@]}" >"$log" 2>&1 &
	applet_pid=$!

	# Poll during the wait, so that an applet that exits early fails at once
	# and its exit code is in the reason.
	for _ in $(seq $((wait_seconds * 10))); do
		fail_if_exited "$name" "$log" "before $wait_seconds s"
		sleep 0.1
	done

	# Then wait for the window and the log lines, and fail only at the
	# deadline, with the first thing still missing and every border seen.
	local deadline=$((SECONDS + settle_seconds)) seen=
	while :; do
		fail_if_exited "$name" "$log" "before its window and its log lines were complete"
		read_state "$name" "$page" "$log"
		if [ -n "$borders" ] && [[ "; $seen; " != *"; $borders; "* ]]; then
			seen="${seen:+$seen; }$borders"
		fi
		[ -z "$lacking" ] && break
		if [ "$SECONDS" -ge "$deadline" ]; then
			fail_run "$name" "$log" "$lacking after $((wait_seconds + settle_seconds)) s" \
				"(borders seen: ${seen:-none})"
		fi
		sleep 0.2
	done
	# The applet has to be up still after its window settled, not only to
	# have shown it.
	fail_if_exited "$name" "$log" "after its window and its log lines were complete"

	# The applet logs every text that its language cuts before the line that
	# the popup was shown, so by now each one is in the log.
	local cut
	if cut=$(grep -m 1 'text cut: ' "$log"); then
		fail_run "$name" "$log" "the translation cuts a text of the popup: $cut"
	fi

	case "$name" in
	plain | popup | settings | about | lang-*)
		echo "sway-check: with no place the panel shows the built-in unknown.svg and no theme icon"
		;;
	edges)
		press_edges "$log"
		fail_if_exited "$name" "$log" "after the presses at the edges"
		echo "sway-check: a press at each edge of the panel button opens the popup, with no resize"
		;;
	from-disk)
		echo "sway-check: the applet shows the saved temperature at start, before any request"
		echo "sway-check: the panel shows a built-in weather file for the saved forecast"
		echo "sway-check: with no saved alert the panel shows no alert mark"
		;;
	from-disk-alert)
		echo "sway-check: with a saved severe alert the alert mark blinks (the large \"!\" by default)"
		;;
	from-disk-popup)
		echo "sway-check: with a saved severe alert the popup shows the alert section first"
		echo "sway-check: once the popup is open the red badge is steady"
		;;
	esac

	stop "$applet_pid"
	applet_pid=
	echo "sway-check: run $name: the applet runs and shows its window with no frame ($app_id)"
}

if [ -n "$from_disk" ]; then
	run from-disk ""
	# Dallas is listed as a US place, so that the place has the US service
	# by default and its saved alert file is read at start; with its area
	# not known the place would have no provider until a request answers.
	printf '%s' '[(name: None, latitude: 32.7767, longitude: -96.797, area: Inside)]' \
		>"$settings/places"
	seed_place 32.7767 -96.7970 32.78,-96.80 dallas-one
	run from-disk-alert ""
	run from-disk-popup popup
else
	run plain ""
	run popup popup
	run settings settings
	run about about
	for folder in "$catalogs"/*/; do
		tag=$(basename -- "$folder")
		# A folder with no catalog file is no translation, and English is
		# the language of the runs above.
		if [ -f "$folder/sundog.ftl" ] && [ "$tag" != en ]; then
			run "lang-$tag" popup "${tag//-/_}"
		fi
	done
	if [ -n "$edges" ]; then
		# The helper stays connected for the whole run; the seat has a
		# pointer only while it does.
		"${session[@]}" WAYLAND_DISPLAY="$display" "$pointer_helper" >"$base/pointer.log" 2>&1 &
		pointer_pid=$!
		for _ in $(seq 50); do
			grep -q '^virtual pointer ready$' "$base/pointer.log" && break
			running "$pointer_pid" || fail "the pointer helper exited: $(tail -n 3 "$base/pointer.log")"
			sleep 0.1
		done
		grep -q '^virtual pointer ready$' "$base/pointer.log" ||
			fail "the pointer helper did not give the seat a pointer within 5 s"
		run edges ""
		stop "$pointer_pid"
		pointer_pid=
	else
		echo "sway-check: the edges run is skipped under flatpak run"
	fi
fi
