# The headless sway session that tools/sway-check.sh and tools/screenshots.sh
# run the applet in, and the proxy settings that keep the applet's requests
# on the machine. Both tools start their session here, so that a change of
# the session reaches both; tools/flatpak.sh passes the same proxy settings
# into the Flatpak sandbox.
#
# This file is sourced, not run, and sourcing it only defines: it starts
# nothing. The tool that sources it defines app_id, the applet's app ID, and
# fail, which prints its message and ends the tool with exit 1.

# Settings for env that point every proxy variable at a closed local port, so
# that each request of the applet fails at once and none leaves the machine.
# NO_PROXY is emptied too, since a host that the caller lists there would be
# reached past the proxy.
closed_proxies=(
	HTTP_PROXY=http://127.0.0.1:9 HTTPS_PROXY=http://127.0.0.1:9
	ALL_PROXY=http://127.0.0.1:9 http_proxy=http://127.0.0.1:9
	https_proxy=http://127.0.0.1:9 all_proxy=http://127.0.0.1:9 NO_PROXY= no_proxy=
)

# Whether the process $1 still runs. A background child that has ended stays
# in the process table, where ps shows it as a zombie, only until bash
# collects it; bash does so by itself soon after and keeps the exit status
# for wait, and from then on neither ps nor kill -0 finds the process. The
# zombie state is tested so that the answer is the same in the short time
# before bash has collected the child.
running() {
	local state
	state=$(ps -o stat= -p "$1" 2>/dev/null) || return 1
	[[ "$state" != Z* ]]
}

# Stop a child process and wait for it. A sway that is still starting when
# a run fails at once can miss the first signal and would keep a plain wait
# here, and the whole tool, waiting for ever; so the signal is sent again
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

# Start sway with its headless backend and the pixman renderer, so that no
# display or graphics card is needed, in the folder $1, which exists and is
# empty. The runtime, config, cache, state and data folders of the session
# are made there, with sway's config and its log sway.log.
#
# The arguments after the folder are given to env before the settings of
# those folders: first any `-u <name>` options, then any <name>=<value>
# settings, since env reads no option after its first setting.
#
# Sets session to the env command that every program of the session starts
# with, sway_pid, display to the name of sway's Wayland socket and ipc to
# the path of its IPC socket. Fails when sway exits at start or does not
# open both sockets within 10 s.
sway_start() {
	local folder=$1 _
	shift
	# The runtime folder holds the sockets, and Wayland clients refuse one
	# that others can read.
	mkdir -m 700 "$folder/runtime"
	mkdir "$folder/config" "$folder/cache" "$folder/state" "$folder/data"

	# Xwayland is not needed and is often not installed; turning it off keeps
	# a missing binary out of the log.
	#
	# The applet's window floats from the moment it maps. Left to itself,
	# sway floats a window only when its minimum size equals its maximum at
	# its first frame. libcosmic fixes the window's size, minimum and maximum
	# alike, when it first fits the window to the applet's content, and that
	# now and then comes after the first frame is drawn: sway then tiles the
	# window and keeps its own frame around it for good, although the applet
	# asked for none. A floating window gets sway's frame only when it asks
	# for one, so with this rule the session shows what the applet asked for
	# and not the order of those two events. The panel does not tile its
	# applets, so the order matters only in this session.
	{
		printf 'xwayland disable\n'
		printf 'for_window [app_id="%s"] floating enable\n' "$app_id"
	} >"$folder/sway.conf"

	# The display and IPC variables of the caller's own session are removed,
	# so that neither sway nor the applet can reach a compositor outside this
	# session. The caller's session bus goes too: through it `flatpak run`
	# would ask the caller's document portal for a folder under the caller's
	# runtime folder, which the sandbox of this session cannot mount, and the
	# applet would not start.
	session=(
		env -u WAYLAND_DISPLAY -u WAYLAND_SOCKET -u DISPLAY -u SWAYSOCK -u I3SOCK
		-u DBUS_SESSION_BUS_ADDRESS -u SUNDOG_OPEN "$@"
		XDG_RUNTIME_DIR="$folder/runtime"
		XDG_CONFIG_HOME="$folder/config"
		XDG_CACHE_HOME="$folder/cache"
		XDG_STATE_HOME="$folder/state"
		XDG_DATA_HOME="$folder/data"
	)

	"${session[@]}" WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman \
		sway -c "$folder/sway.conf" >"$folder/sway.log" 2>&1 &
	sway_pid=$!

	# sway names its Wayland socket and its IPC socket when it is ready; wait
	# up to 10 s for both.
	display=
	ipc=
	for _ in $(seq 100); do
		running "$sway_pid" || fail "sway exited at start: $(tail -n 3 "$folder/sway.log")"
		display=$(find "$folder/runtime" -maxdepth 1 -name 'wayland-*' ! -name '*.lock' -printf '%f\n' | head -n 1)
		ipc=$(find "$folder/runtime" -maxdepth 1 -name 'sway-ipc.*.sock' | head -n 1)
		[ -n "$display" ] && [ -n "$ipc" ] && break
		sleep 0.1
	done
	if [ -z "$display" ] || [ -z "$ipc" ]; then
		fail "sway did not open its sockets within 10 s"
	fi
}
