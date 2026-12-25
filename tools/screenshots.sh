#!/usr/bin/env bash
# Make two of the three pictures of the README again, each in a headless sway
# session that this script starts for it:
#
#   docs/screenshots/settings.png  the settings page, with the card for
#                                  adding a place and the unit choices
#   docs/screenshots/alerts.png    the popup for Denver with an active alert
#                                  above its forecast, and the alert mark on
#                                  the panel button
#
# The third, docs/screenshots/popup.png at the top of the README, was cut by
# hand from a real COSMIC desktop, and is replaced by hand when the popup
# changes.
#
# usage: screenshots.sh [<command> [<argument> ...]]
#
# The command starts the applet; it is the debug binary of Cargo's target
# folder by default (CARGO_TARGET_DIR, else target/), which `make screenshots`
# builds first.
#
# The session is set up as tools/sway-check.sh sets up its own: sway's
# headless backend with the pixman renderer, so that no display or graphics
# card is needed, and new, empty config, cache, state and runtime folders
# under one new folder, which is removed at the end. That folder is in the
# build cache folder, which SUNDOG_CACHE_DIR names and tools/cache-dir.sh
# chooses when it is not set.
# The applet so reads no settings of the account, and with an empty config
# it draws the theme that libcosmic gives by default. Every proxy variable
# points at a closed local port, so a request of the applet fails at once
# and none leaves the machine; the forecast and the alert it shows are
# recorded answers from tests/data/.
#
# The applet opens the page by itself through SUNDOG_OPEN, since a headless
# sway has no pointer to press the panel button with, and logs when the
# compositor has shown it. The picture is taken after that line, with the
# capture program grim, which a developer installs; it is no dependency of
# the applet. The output's size and scale are fixed here, so that every run
# gives the same kind of picture, though not the same bytes. The picture is
# cut to the part of the output that the applet's window and popup cover.
#
# Exit 0 when both pictures are written. Otherwise exit 1 with the reason,
# and the end of the applet's log when the applet is the cause.

set -euo pipefail

app_id=io.github.elalonde.sundog
here=$(dirname -- "$(realpath -- "${BASH_SOURCE[0]}")")
pictures="$here/../docs/screenshots"
# Large enough for the panel button in the middle and the popup below it at
# its full height; a popup that does not fit on the output is not drawn.
output_width=1600
output_height=2000
# How long the applet may take to show its page before the run fails.
show_seconds=60
# How long each seeded answer stays fresh. The applet asks again for an
# answer that is no longer fresh, which fails here and would put an error
# line into the picture, so the picture has to be taken well within this
# time; the script checks that it was.
fresh_seconds=300
# How many times a picture is started again when its popup was not drawn.
attempts=8
# The panel button alone is far less tall than this; a drawn region this
# tall or more holds the popup too.
popup_least_height=200

fail() {
	echo "screenshots: $*" >&2
	exit 1
}

# Look for the capture program before anything starts, so that a machine
# without it learns at once what to install.
command -v grim >/dev/null ||
	fail "the capture program grim is missing: install the package grim"
for tool in sway swaymsg python3 taskset; do
	command -v "$tool" >/dev/null || fail "$tool is missing"
done

if [ "$#" -eq 0 ]; then
	# Cargo builds into CARGO_TARGET_DIR when it is set, so the binary is
	# looked for there first; a fixed target/ would run a stale build.
	set -- "${CARGO_TARGET_DIR:-$here/../target}/debug/cosmic-ext-applet-sundog"
fi
command=("$@")
if [ "$#" -eq 1 ] && [ ! -x "$1" ]; then
	fail "the applet is not built: $1 (cargo build)"
fi

# Sets cache_root, the build cache folder, and makes the folder.
source "$here/cache-dir.sh"
base=$(mktemp -d "$cache_root/screenshots.XXXXXX")
sway_pid=
applet_pid=

# Whether the process runs still: an ended child that has not been waited
# for yet stays in the process table, and kill -0 still finds it there.
running() {
	local state
	state=$(ps -o stat= -p "$1" 2>/dev/null) || return 1
	[[ "$state" != Z* ]]
}

# Stop a child process and wait for it, sending the signal again every
# second, since a sway that is still starting can miss the first one; after
# 10 s the process is killed.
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

# Stop the applet and sway of the current attempt.
stop_session() {
	local pid
	for pid in "$applet_pid" "$sway_pid"; do
		if [ -n "$pid" ] && kill -0 "$pid" 2>/dev/null; then
			stop "$pid"
		fi
	done
	applet_pid=
	sway_pid=
}

# Stop every process and remove the folder however the script ends, so that
# a failed run does not leave a compositor running or files behind.
cleanup() {
	stop_session
	rm -rf -- "$base"
}
trap cleanup EXIT

# A picture that fails because of the applet: the reason and the end of its
# log.
fail_applet() {
	local log=$1
	shift
	{
		echo "screenshots: $*"
		echo "screenshots: the last 20 lines of the applet's standard error:"
		tail -n 20 "$log"
	} >&2
	exit 1
}

# Wait until the log $1 holds a line that matches the extended pattern $2,
# and fail with the reason $3 when the applet exits or the time is up. The
# log may not exist yet just after the applet was started.
wait_for_line() {
	local log=$1 pattern=$2 reason=$3 deadline=$((SECONDS + show_seconds))
	until grep -qE -- "$pattern" "$log" 2>/dev/null; do
		running "$applet_pid" || fail_applet "$log" "the applet exited: $reason"
		[ "$SECONDS" -lt "$deadline" ] ||
			fail_applet "$log" "$reason within $show_seconds s"
		sleep 0.2
	done
}

# The region of the output that is not the background, as grim's geometry
# "x,y widthxheight". It reads a binary PPM picture on standard input and
# takes the colour of the top left pixel, which nothing covers, as the
# background.
drawn_region() {
	python3 -c '
import sys
data = sys.stdin.buffer.read()
fields, start = [], 0
while len(fields) < 4:
    while data[start:start + 1].isspace():
        start += 1
    end = start
    while not data[end:end + 1].isspace():
        end += 1
    fields.append(data[start:end])
    start = end
start += 1
width, height = int(fields[1]), int(fields[2])
pixels = data[start:start + width * height * 3]
background = pixels[:3]
rows = [y for y in range(height)
        if pixels[y * width * 3:(y + 1) * width * 3] != background * width]
if not rows:
    sys.exit("the output shows nothing but its background")
columns = [x for x in range(width)
           if any(pixels[(y * width + x) * 3:(y * width + x + 1) * 3] != background
                  for y in range(rows[0], rows[-1] + 1))]
print(f"{columns[0]},{rows[0]} {columns[-1] - columns[0] + 1}x{rows[-1] - rows[0] + 1}")
'
}

# One attempt at a picture: start sway with new folders, let the function $3
# seed the config and the cache, start the applet with SUNDOG_OPEN=$2, wait
# for the log lines given after it, and find the drawn part of the output.
# Sets drawn to that region when it holds the popup, and leaves it empty
# when the popup is not on the output.
drawn=
attempt() {
	local name=$1 page=$2 seed=$3
	shift 3
	local run="$base/$name"
	drawn=
	rm -rf -- "$run"
	mkdir -p "$run"
	# The runtime folder holds the sockets, and Wayland clients refuse one
	# that others can read.
	mkdir -m 700 "$run/runtime"
	mkdir "$run/config" "$run/cache" "$run/state" "$run/data"

	# The applet's window floats, as a panel button does, rather than being
	# tiled to fill the output. Xwayland is not needed and is often not
	# installed.
	{
		printf 'xwayland disable\n'
		printf 'for_window [app_id="%s"] floating enable\n' "$app_id"
	} >"$run/sway.conf"

	# The caller's own display, IPC and session bus are removed, so that
	# neither sway nor the applet can reach anything outside this run. The
	# language is fixed to English, whatever the account's locale.
	local session=(
		env -u WAYLAND_DISPLAY -u WAYLAND_SOCKET -u DISPLAY -u SWAYSOCK -u I3SOCK
		-u DBUS_SESSION_BUS_ADDRESS -u SUNDOG_OPEN -u LANGUAGE
		XDG_RUNTIME_DIR="$run/runtime"
		XDG_CONFIG_HOME="$run/config"
		XDG_CACHE_HOME="$run/cache"
		XDG_STATE_HOME="$run/state"
		XDG_DATA_HOME="$run/data"
		LANG=en_US.UTF-8 LC_ALL=en_US.UTF-8
	)

	"${session[@]}" WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman \
		sway -c "$run/sway.conf" >"$run/sway.log" 2>&1 &
	sway_pid=$!

	# sway names its Wayland socket and its IPC socket when it is ready;
	# wait up to 10 s for both.
	local display='' ipc=''
	for _ in $(seq 100); do
		running "$sway_pid" || fail "sway exited at start: $(tail -n 3 "$run/sway.log")"
		display=$(find "$run/runtime" -maxdepth 1 -name 'wayland-*' ! -name '*.lock' -printf '%f\n' | head -n 1)
		ipc=$(find "$run/runtime" -maxdepth 1 -name 'sway-ipc.*.sock' | head -n 1)
		[ -n "$display" ] && [ -n "$ipc" ] && break
		sleep 0.1
	done
	if [ -z "$display" ] || [ -z "$ipc" ]; then
		fail "sway did not open its sockets within 10 s"
	fi
	# A mode with no refresh rate leaves the headless output with none,
	# and it would then never draw a new frame.
	swaymsg -s "$ipc" -- output '*' mode --custom "${output_width}x${output_height}@60Hz" scale 1 \
		>/dev/null || fail "sway did not set the size of its output"

	"$seed" "$run"

	# The applet opens the page as soon as sway first configures its window,
	# which can come before the window's first frame, and sway never draws
	# a popup of a window that had no frame yet when the popup was made.
	# Kept on one processor, the applet draws that frame first far more
	# often; when it still does not, the attempt is made again.
	local log="$run/applet.log"
	"${session[@]}" HTTP_PROXY=http://127.0.0.1:9 HTTPS_PROXY=http://127.0.0.1:9 \
		ALL_PROXY=http://127.0.0.1:9 http_proxy=http://127.0.0.1:9 \
		https_proxy=http://127.0.0.1:9 all_proxy=http://127.0.0.1:9 NO_PROXY= no_proxy= \
		SUNDOG_OPEN="$page" WAYLAND_DISPLAY="$display" \
		taskset -c 0 "${command[@]}" >"$log" 2>&1 &
	applet_pid=$!

	local shown=$page
	[ "$page" = popup ] && shown=forecast
	wait_for_line "$log" "popup shown: $shown\$" "the popup was not shown on the $shown page"
	local pattern
	for pattern in "$@"; do
		wait_for_line "$log" "$pattern" "the log has no line that matches: $pattern"
	done
	# The line comes with the popup's first frame; the icons and the text
	# of a frame or two later are given time to arrive.
	sleep 2

	local region
	region=$(WAYLAND_DISPLAY="$display" XDG_RUNTIME_DIR="$run/runtime" grim -t ppm - |
		drawn_region) || fail "the output of the $name picture could not be read"
	if [ "${region##*x}" -lt "$popup_least_height" ]; then
		stop_session
		return 0
	fi
	mkdir -p "$pictures"
	WAYLAND_DISPLAY="$display" XDG_RUNTIME_DIR="$run/runtime" \
		grim -g "$region" "$pictures/$name.png" ||
		fail "grim could not write $pictures/$name.png"

	# A round that failed would show an error line in the popup, and an
	# answer no longer fresh means that one was asked for.
	if grep -q 'round failed' "$log"; then
		fail_applet "$log" "the applet asked for an answer before the $name picture was taken"
	fi
	python3 -c '
import datetime, json, pathlib, sys
now = datetime.datetime.now(datetime.timezone.utc)
for path in pathlib.Path(sys.argv[1]).glob("*/nws-*.json"):
    until = json.loads(path.read_text(encoding="utf-8"))["fresh_until"]
    if datetime.datetime.fromisoformat(until.replace("Z", "+00:00")) <= now:
        sys.exit(f"{path.name} was no longer fresh when the picture was taken")
' "$run/cache" || fail "the $name picture was taken too late"

	stop_session
	drawn=$region
}

# Make the picture docs/screenshots/$1.png, with the arguments of attempt.
picture() {
	local name=$1 number
	for number in $(seq "$attempts"); do
		attempt "$@"
		if [ -n "$drawn" ]; then
			echo "screenshots: wrote docs/screenshots/$name.png ($drawn)"
			return 0
		fi
		echo "screenshots: the popup of the $name picture was not drawn, attempt $number of $attempts"
	done
	fail "the popup of the $name picture was not drawn in $attempts attempts"
}

# The settings page needs no place: with none, the card for adding one and
# the unit choices are all there is, and the applet makes no request.
seed_nothing() {
	:
}

# Denver's recorded forecast and its handwritten Winter Storm Warning, each
# set moved in time on its own so that it arrived just now, and the config's
# place set to Denver.
seed_denver() {
	local run=$1
	local cache="$run/cache/$app_id" settings="$run/config/cosmic/$app_id/v1"
	local recorded="$here/../tests/data/nws/denver"
	python3 "$here/seed-cache.py" --fresh "$fresh_seconds" "$cache" nws 39.74,-104.99 0 \
		"$recorded"/{points,forecast,hourly,griddata,stations,observation-kapa}.json ||
		fail "the forecast cache files could not be written"
	python3 "$here/seed-cache.py" --fresh "$fresh_seconds" "$cache" nws 39.74,-104.99 0 \
		"$here/../tests/data/pictures/alerts/denver-one.json" ||
		fail "the alert cache file could not be written"
	mkdir -p "$settings"
	printf '%s' 39.7392 >"$settings/latitude"
	printf '%s' -104.9903 >"$settings/longitude"
}

picture settings settings seed_nothing
# The popup has to show the alert first in its body, and the panel button
# the red badge of a severe alert, steady since the open of the popup marks
# the alert as read.
picture alerts popup seed_denver \
	'popup body: Alerts \(1 active\)' \
	'alert mark: severe, #[0-9A-F]+, steady$'
