#!/bin/bash
# Test the headless sway check itself. It passes for the real applet, plain,
# with a forecast on disk and with a home folder of its own, without writing
# outside its own folder, also when the window shows only after the first
# 10 s. It fails for an applet that exits at start, for one that stays up but
# never shows a window, for a window with a frame, for a panel icon that the
# binary does not hold, with no place and with a forecast on disk, with a
# forecast on disk for an applet that does not show it, that does not show
# the saved alert, that shows the saved alert as read before any popup
# opened, that leaves it unread once the popup is open, or whose popup logs
# no body, and it passes when the read of the saved alert ends before the
# popup opens. It fails for an applet that ignores the start option that
# opens the popup, for one that exits after the popup opened, for one that
# opens the settings page when asked for the About page, for one that exits
# after the About page opened, for one whose popup does not open on a press
# at the edge of the panel button, and for one that asks to resize its
# window there. An applet that starts only in an empty home folder of its
# own passes with --own-home and fails without it. It also feeds the check's
# reading of the Wayland log lines in each form that the Wayland library
# writes: a resize request or a resize shape fails it, and a log with
# neither passes. Last, it checks that the check starts the applet five
# times, the edges run last, and once more for each translation in its
# catalog folder under that translation's LC_ALL, that it fails for an
# applet that logs a text cut by a translation, and that through `flatpak
# run` it starts it four times and once for each translation, each with
# --die-with-parent, and says that it skipped the edges run.
#
# usage: sway-check-test.sh    (from any folder; the binary and the pointer
# helper of the edges run, `cargo build --example virtual-pointer`, must be
# built)
set -euo pipefail

here=$(dirname -- "$(realpath -- "${BASH_SOURCE[0]}")")
check="$here/../tools/sway-check.sh"
# Sets cache_root, the build cache folder, where the check makes the folder of
# each run. The test looks there for what a run leaves behind.
source "$here/../tools/cache-dir.sh"
failures=0

fail() {
	echo "sway-check-test: FAIL: $*" >&2
	failures=$((failures + 1))
}

# Run the command given after the first two arguments, a run of the check on
# an applet that is broken on purpose, and count a failure of this test
# unless the check fails with a line of its standard error that matches the
# pattern $2, a basic regular expression. The pattern is what tells a check
# that caught the applet from a wrapper that broke in some other way, which
# would fail the check just the same. $1 names the applet in the messages,
# as in "an applet that exits at start".
expect_failure() {
	local what=$1 pattern=$2 reason
	shift 2
	if reason=$("$@" 2>&1 >/dev/null); then
		fail "the check passes for $what"
	elif ! grep -q -- "$pattern" <<<"$reason"; then
		fail "the check fails for $what, but not for that reason: $(head -n 1 <<<"$reason")"
	fi
}

# The places where sway, the applet or the libraries under them would write
# when the check's folders were not set: the config, cache, state and data
# folders of the user, the folders that Flatpak keeps for its apps, and the
# user's runtime folder with its sockets, each with everything under it.
watched=(
	"$HOME/.config" "$HOME/.cache" "$HOME/.local/state" "$HOME/.local/share"
	"$HOME/.var" "${XDG_RUNTIME_DIR:-/run/user/$(id -u)}"
)
# Places where a program writes a file of its own at the top, without a
# folder: the home folder itself, and /tmp, where sway puts its socket when
# it has no runtime folder. Only their top level is read, since below it
# lie the user's own files and the folders of other programs.
shallow=("$HOME" /tmp)
# Names that only this applet, sway or libcosmic would create there. Other
# programs of the user may write to the same folders during the test, so a
# file counts only when its name points at this run. The applet's own
# folders carry its app ID, so every file in them counts.
written_by_run='(cosmic|sundog|sway|wayland-|fontconfig|mesa_shader)'
own_folder='/io\.github\.elalonde\.sundog/'

# The check waits up to 30 s after its first 10 s for a window or a log line
# that comes late. An applet that is broken on purpose never gets there, so
# it fails only at that deadline; those cases run with a deadline of 2 s, so
# that the test does not wait half a minute for each of them.
broken_settle=(env SWAY_CHECK_SETTLE_SECONDS=2)

marker=$(mktemp "$cache_root/sway-check-test.XXXXXX")
logs=$(mktemp -d "$cache_root/sway-check-test-logs.XXXXXX")
trap 'rm -f -- "$marker"; rm -rf -- "$logs"' EXIT

# The check makes one run of the popup for each translation of the catalog
# folder. The cases that are not about translations read a folder with
# English alone, so that each starts the applet as often as it says whatever
# translations the tree ships. The cases about translations read a folder
# with English, two translations, and a folder with no catalog file, which
# is no translation. The account's own LC_ALL would be noted by the cases
# that note each start, so it is removed.
unset LC_ALL
english_only="$logs/catalogs-en"
mkdir -p "$english_only/en"
: >"$english_only/en/sundog.ftl"
export SWAY_CHECK_CATALOGS="$english_only"
translations="$logs/catalogs"
mkdir -p "$translations/en" "$translations/eo" "$translations/pt-BR" "$translations/notes"
for tag in en eo pt-BR; do
	: >"$translations/$tag/sundog.ftl"
done

# The edges run fails when the applet's Wayland log holds a resize request of
# its window or a cursor shape of 18 to 29, the arrows of a resize border.
# Version 1.23 of the Wayland library writes an object as `xdg_toplevel#12`,
# older ones as `xdg_toplevel@12`; the last form has no mark at all. Each
# line below sits among lines that are no resize, and each form has to fail
# the reading, with the reason that names what was found. The lines with
# neither, shapes 1, 17 and 30 among them, which border the resize values,
# have to pass.
cat >"$logs/quiet.log" <<'EOF'
[1234567.890] {Default Queue}  -> xdg_toplevel#12.set_title("Sundog")
[1234567.891] {Default Queue} xdg_toplevel#12.configure(0, 0, array[0])
[1234567.892] {Default Queue}  -> wp_cursor_shape_device_v1#31.set_shape(4321, 1)
[1234567.893] {Default Queue}  -> wp_cursor_shape_device_v1#31.set_shape(4321, 30)
[1234567.894]  -> wp_cursor_shape_device_v1@31.set_shape(4321, 17)
[1234567.895] {Default Queue} wl_pointer#9.button(4322, 3456789, 272, 1)
popup shown: forecast
EOF
if ! reason=$("$check" --edge-log "$logs/quiet.log" 2>&1); then
	fail "the check reads a resize in a log that holds none: $reason"
fi
for mark in '#' '@' ''; do
	for case in \
		"request|-> xdg_toplevel${mark}12.resize(wl_seat${mark}5, 4321, 1)|the applet asked to resize its window" \
		"shape 18|-> wp_cursor_shape_device_v1${mark}31.set_shape(4321, 18)|the pointer took a resize shape" \
		"shape 29|-> wp_cursor_shape_device_v1${mark}31.set_shape(4321, 29)|the pointer took a resize shape"; do
		IFS='|' read -r what line expected <<<"$case"
		{
			head -n 3 "$logs/quiet.log"
			echo "[1234567.896] {Default Queue}  $line"
			tail -n 4 "$logs/quiet.log"
		} >"$logs/resize.log"
		if reason=$("$check" --edge-log "$logs/resize.log" 2>&1); then
			fail "the check reads no resize in a log with the $what line in the form \"${mark:-no mark}\""
		elif ! grep -qF -- "$expected" <<<"$reason"; then
			fail "the check fails on the $what line in the form \"${mark:-no mark}\", but not for that reason: $reason"
		fi
	done
done

before=$(find "$cache_root" -maxdepth 1 -name 'sway-check.*' | sort)

# The real applet starts, stays up and shows its window, in each way that
# the check runs it: plain, with a forecast on disk, and with a home folder
# of its own.
for mode in plain --from-disk --own-home; do
	options=()
	[ "$mode" = plain ] || options=("$mode")
	if ! "$check" "${options[@]}" >/dev/null; then
		fail "the check fails for the real applet ($mode)"
	fi
done

# Nothing new under the watched folders, apart from the project's own cache
# folder, where the check keeps its run. In the shallow places only the top
# level is read. Each entry counts by its own name, or by lying in a folder
# of the applet, and never by the rest of its path, since the path of a
# folder above it may hold any word. find gives each entry as its path, a
# tab and its name, and the name has no slash, so the folder of the applet
# can only match in the path.
outside=$(
	{
		find "${watched[@]}" -path "$cache_root" -prune -o -newer "$marker" -printf '%p\t%f\n' 2>/dev/null
		find "${shallow[@]}" -mindepth 1 -maxdepth 1 -newer "$marker" -printf '%p\t%f\n' 2>/dev/null
	} | grep -E -e $'\t'".*$written_by_run" -e "$own_folder" | cut -f1 || true
)
if [ -n "$outside" ]; then
	fail "the check wrote outside its folder: $(head -n 3 <<<"$outside")"
fi

# The check removes its folder when it ends.
after=$(find "$cache_root" -maxdepth 1 -name 'sway-check.*' | sort)
if [ "$before" != "$after" ]; then
	fail "the check left its folder behind"
fi

# An applet that exits at start makes the check fail.
expect_failure "an applet that exits at start" \
	'^sway-check: run plain: the applet exited with code 1 before ' \
	"$check" sh -c 'exit 1'

# An applet that runs but never maps a window makes the check fail.
expect_failure "an applet that shows no window" \
	'^sway-check: run plain: no visible window with app ID ' \
	"${broken_settle[@]}" "$check" sleep 60

# The real applet with a frame that sway draws around its window makes the
# check fail. The command runs inside the check's session, so it finds the
# session's sway through the runtime folder that the check set.
applet="${CARGO_TARGET_DIR:-$here/../target}/debug/cosmic-ext-applet-sundog"
framed='"$0" & sleep 3
swaymsg -s "$(ls "$XDG_RUNTIME_DIR"/sway-ipc.*.sock)" \
	"[app_id=io.github.elalonde.sundog] border normal" >/dev/null
wait'
expect_failure "an applet window with a frame" \
	'^sway-check: run plain: the window of .* has the border "normal", not "csd": it has a frame' \
	"${broken_settle[@]}" "$check" sh -c "$framed" "$applet"

# The real applet whose log says that each icon file it shows is not built
# in, as it would for a name that the binary holds no bytes for, makes the
# check fail: with no place, for want of the built-in unknown.svg, and with a
# forecast on disk, for want of a built-in weather file. Each names its run.
not_built_in='"$0" 2>&1 | sed -u "s/, built in, [0-9]* bytes\$/, not built in/"'
expect_failure "an applet whose panel icon is not built in" \
	'^sway-check: run plain: the panel did not show the built-in unknown.svg' \
	"${broken_settle[@]}" "$check" sh -c "$not_built_in" "$applet"
expect_failure "an applet whose weather icon is not built in" \
	'^sway-check: run from-disk: the panel did not show a built-in weather file' \
	"${broken_settle[@]}" "$check" --from-disk sh -c "$not_built_in" "$applet"

# The real applet that starts only 11 s after the check started it shows its
# window after the first 10 s are over, as a slow machine or sandbox may. A
# single reading at 10 s would fail it; the check waits for the window and
# passes.
late='sleep 11; exec "$0"'
if ! "$check" sh -c "$late" "$applet" >/dev/null; then
	fail "the check fails for an applet whose window shows after 10 s"
fi

# The real applet started with an empty cache folder of its own, so that it
# cannot find the saved forecast, makes the check with a forecast on disk
# fail.
no_cache='XDG_CACHE_HOME="$XDG_CACHE_HOME/empty" exec "$0"'
expect_failure "an applet that does not show the saved forecast" \
	'^sway-check: run from-disk: the applet did not show the saved temperature at start' \
	"${broken_settle[@]}" "$check" --from-disk sh -c "$no_cache" "$applet"

# The real applet whose saved alert answer is removed before it starts finds
# no alert on disk, so the run with a saved severe alert makes the check with
# a forecast on disk fail, and names that run; the run before it, whose saved
# answer holds no alert, still passes.
no_alerts='rm -f -- "$XDG_CACHE_HOME/io.github.elalonde.sundog/nws-alerts.json"; exec "$0"'
expect_failure "an applet that does not show the saved alert" \
	'^sway-check: run from-disk-alert: ' \
	"${broken_settle[@]}" "$check" --from-disk sh -c "$no_alerts" "$applet"

# The real applet whose log shows the saved alert's mark steady when no popup
# has opened looks like an applet that marks alerts as read at start, before
# anyone has seen them. The check with a forecast on disk fails in the alert
# run, which opens no popup and needs the mark to blink.
# The wrapper replaces itself with the applet and passes its output through
# sed, so that the check's stop of each run ends the applet itself and no
# window of one run is left in the tree for the next.
read_at_start='[ -z "${SUNDOG_OPEN:-}" ] || exec "$0"
exec "$0" > >(sed -u "s/\(at start the panel shows the alert mark: .*\), blink\$/\1, steady/") 2>&1'
expect_failure "an applet that marks the saved alert as read before the popup opens" \
	'^sway-check: run from-disk-alert: the applet did not show the blinking alert mark' \
	"${broken_settle[@]}" "$check" --from-disk bash -c "$read_at_start" "$applet"

# The end of the read of the saved answers and the open of the popup come in
# no fixed order, so the real applet logs either the mark steady at start, or
# the mark blinking at start and then steady at the open. The wrappers below
# give the run that opens the popup one fixed log whatever the order was.

# The real applet whose log in the run that opens the popup shows the read
# ending first: the mark blinks at start, and the open then logs it steady.
# The check passes, since a line with blink before the steady one is no
# failure.
read_first='[ -n "${SUNDOG_OPEN:-}" ] || exec "$0"
exec "$0" > >(sed -u "s/^\(.*\)at start the panel shows the alert mark: \(.*\), steady\$/\1at start the panel shows the alert mark: \2, blink\n\1the open of the popup changes the alert mark: \2, steady/") 2>&1'
if ! "$check" --from-disk bash -c "$read_first" "$applet" >/dev/null; then
	fail "the check fails for an applet whose read of the saved alert ends before the popup opens"
fi

# The real applet whose log shows the saved alert's mark only at start, still
# blinking, after SUNDOG_OPEN opened the popup looks like an applet whose
# popup leaves the alert unread. The runs before it still pass, and the
# check fails in the run that opens the popup on the saved alert.
unread_after_open='[ -n "${SUNDOG_OPEN:-}" ] || exec "$0"
exec "$0" > >(sed -u -e "/the open of the popup changes the alert mark: /d" -e "s/\(at start the panel shows the alert mark: .*\), steady\$/\1, blink/") 2>&1'
expect_failure "an applet whose open popup leaves the saved alert unread" \
	'^sway-check: run from-disk-popup: the applet did not show the alert mark steady' \
	"${broken_settle[@]}" "$check" --from-disk bash -c "$unread_after_open" "$applet"

# The real applet whose log in the run that opens the popup has no line of
# the popup's body looks like an applet whose popup does not show the saved
# alert. The check fails in that run, for that reason.
no_body='[ -n "${SUNDOG_OPEN:-}" ] || exec "$0"
exec "$0" > >(sed -u "/popup body: /d") 2>&1'
expect_failure "an applet whose popup logs no body" \
	'^sway-check: run from-disk-popup: the popup did not show the saved alert first in its body' \
	"${broken_settle[@]}" "$check" --from-disk bash -c "$no_body" "$applet"

# With --own-home the applet's HOME is an empty folder beside its cache
# folder, inside the check's own folder, where `flatpak run` keeps the app's
# data. The wrapper starts the applet only in that case, so the check passes
# with the option and fails without it.
own_home='[ "$(dirname -- "$HOME")" = "$(dirname -- "$XDG_CACHE_HOME")" ] &&
	[ -z "$(ls -A -- "$HOME")" ] && exec "$0"'
if ! "$check" --own-home sh -c "$own_home" "$applet" >/dev/null; then
	fail "the check with --own-home does not give the applet a HOME of its own"
fi
expect_failure "an applet that starts only in a HOME of its own, without --own-home" \
	'^sway-check: run plain: the applet exited with code 1 before ' \
	"$check" sh -c "$own_home" "$applet"

# The real applet started with the start option removed shows no popup, so
# the run with SUNDOG_OPEN=popup makes the check fail, and names that run.
ignored='unset SUNDOG_OPEN; exec "$0"'
expect_failure "an applet that ignores the start option" \
	'^sway-check: run popup: ' \
	"${broken_settle[@]}" "$check" sh -c "$ignored" "$applet"

# The real applet that is stopped a few seconds after the start option has
# opened its popup makes the check fail: the applet has to stay up with the
# popup open, not only show it.
exits='[ -n "${SUNDOG_OPEN:-}" ] || exec "$0"
"$0" & pid=$!
sleep 4
kill "$pid"
wait "$pid"
exit 0'
expect_failure "an applet that exits after the popup opens" \
	'^sway-check: run popup: the applet exited' \
	"$check" sh -c "$exits" "$applet"

# The real applet started with `SUNDOG_OPEN=about` turned into `settings`
# shows its popup, but on the settings page, so the run with
# SUNDOG_OPEN=about makes the check fail, and names that run; the three runs
# before it still pass.
about_as_settings='[ "${SUNDOG_OPEN:-}" = about ] && export SUNDOG_OPEN=settings
exec "$0"'
expect_failure "an applet that opens the settings page for about" \
	'^sway-check: run about: the applet did not log that the popup was shown on the about page' \
	"${broken_settle[@]}" "$check" sh -c "$about_as_settings" "$applet"

# The real applet that is stopped a few seconds after the About page has
# opened makes the check fail in the about run: the applet has to stay up
# with that page open too.
about_exits='[ "${SUNDOG_OPEN:-}" = about ] || exec "$0"
"$0" & pid=$!
sleep 4
kill "$pid"
wait "$pid"
exit 0'
expect_failure "an applet that exits after the About page opens" \
	'^sway-check: run about: the applet exited' \
	"$check" sh -c "$about_exits" "$applet"

# The real applet whose log loses the line that the popup was shown, in the
# run that presses the panel button at its edges, looks like an applet whose
# edge presses open nothing. Only that run sets WAYLAND_DEBUG, so the runs
# before it still pass, and the check fails at the first edge, the top.
edge_dead='[ -n "${WAYLAND_DEBUG:-}" ] || exec "$0"
"$0" 2>&1 | sed -u "/popup shown: forecast/d"'
expect_failure "an applet whose popup does not open at the edges" \
	'^sway-check: run edges: the press at the top edge ([0-9]*,[0-9]*) did not open the popup' \
	"${broken_settle[@]}" "$check" sh -c "$edge_dead" "$applet"

# The real applet whose log, in the run that presses the edges, also holds a
# request to resize its window, written in the older form of the Wayland
# library's log, looks like an applet with a resize border. Its popup still
# opens at each edge, so only the reading of the log can fail the check,
# and it does so after the first press, at the top edge.
edge_resize='[ -n "${WAYLAND_DEBUG:-}" ] || exec "$0"
echo "[1234567.890]  -> xdg_toplevel@12.resize(wl_seat@5, 4321, 1)" >&2
exec "$0"'
expect_failure "an applet that asks to resize its window at the edges" \
	'^sway-check: run edges: after the press at the top edge ([0-9]*,[0-9]*), the applet asked to resize its window' \
	"$check" sh -c "$edge_resize" "$applet"

# With no option the check starts the applet five times: plain, with the
# popup, the settings and the About page asked for, and last the edges run,
# the only one with WAYLAND_DEBUG. The real applet, started through a
# wrapper that notes each start in a file outside the check's folder, has to
# show exactly that order.
starts="$logs/starts"
note_start='printf "%s\n" "${SUNDOG_OPEN:-none}${LC_ALL:+ in $LC_ALL}${WAYLAND_DEBUG:+ with WAYLAND_DEBUG}" >>"$1"
exec "$0"'
if ! "$check" sh -c "$note_start" "$applet" "$starts" >/dev/null; then
	fail "the check fails for the real applet started through a wrapper"
elif [ "$(cat "$starts")" != "$(printf '%s\n' none popup settings about 'none with WAYLAND_DEBUG')" ]; then
	fail "the check does not run the applet five times with the edges run last: $(tr '\n' ',' <"$starts")"
fi

# With the two translations in the catalog folder, the check makes one more
# run of the popup for each of them, after the About run and before the
# edges run, with LC_ALL set to its tag and `_` in place of `-`.
lang_starts="$logs/lang-starts"
if ! SWAY_CHECK_CATALOGS="$translations" "$check" sh -c "$note_start" "$applet" "$lang_starts" >/dev/null; then
	fail "the check fails for the real applet with two translations"
elif [ "$(cat "$lang_starts")" != "$(printf '%s\n' none popup settings about 'popup in eo' 'popup in pt_BR' 'none with WAYLAND_DEBUG')" ]; then
	fail "the check does not run the popup once in each translation: $(tr '\n' ',' <"$lang_starts")"
fi

# The real applet whose log under LC_ALL=eo holds a line `text cut:` before
# the line that the popup was shown looks like an applet whose Esperanto
# translation is too long for the popup. The runs before it pass, and the
# check fails in the run of Esperanto, for that reason.
cut_in_eo='[ "${LC_ALL:-}" = eo ] || exec "$0"
exec "$0" > >(sed -u "s/^\(.*\)popup shown: forecast\$/\1text cut: popup-back-to-now\n&/") 2>&1'
expect_failure "an applet that cuts a text in Esperanto" \
	'^sway-check: run lang-eo: the translation cuts a text of the popup: .*text cut: popup-back-to-now$' \
	env SWAY_CHECK_CATALOGS="$translations" "$check" bash -c "$cut_in_eo" "$applet"

# A command that starts with `flatpak run` gets the four runs and the run of
# each of the two translations, and no edges run, and the check says that it
# skipped it. Every `flatpak run` it starts has --die-with-parent, without
# which stopping one run would leave the applet of the sandbox in the tree
# for the next, and the locale of a translation's run is an --env option, so
# that it holds inside the sandbox. A stand-in `flatpak`, found first on
# PATH, notes its arguments and starts the real applet with the start option
# and the locale of its --env, so no bundle has to be installed.
mkdir "$logs/bin"
flatpak_args="$logs/flatpak-args"
cat >"$logs/bin/flatpak" <<EOF
#!/bin/sh
printf '%s|' "\$@" >>"$flatpak_args"
echo >>"$flatpak_args"
for argument; do
	case "\$argument" in
	--env=SUNDOG_OPEN=*) export SUNDOG_OPEN="\${argument#--env=SUNDOG_OPEN=}" ;;
	--env=LC_ALL=*) export LC_ALL="\${argument#--env=LC_ALL=}" ;;
	esac
done
exec "$applet"
EOF
chmod +x "$logs/bin/flatpak"
if ! output=$(PATH="$logs/bin:$PATH" SWAY_CHECK_CATALOGS="$translations" "$check" flatpak run io.github.elalonde.sundog); then
	fail "the check fails for the real applet started through flatpak run"
else
	if ! grep -qx 'sway-check: the edges run is skipped under flatpak run' <<<"$output"; then
		fail "the check under flatpak run does not say that it skipped the edges run"
	fi
	if [ "$(wc -l <"$flatpak_args")" -ne 6 ]; then
		fail "the check under flatpak run does not start the applet six times: $(tr '\n' ' ' <"$flatpak_args")"
	fi
	if grep -v -- '|--die-with-parent|' "$flatpak_args" | grep -q .; then
		fail "a flatpak run of the check lacks --die-with-parent: $(grep -v -- '--die-with-parent' "$flatpak_args" | head -n 1)"
	fi
	if [ "$(grep -o 'SUNDOG_OPEN=[a-z]*' "$flatpak_args" | tr '\n' ' ')" != 'SUNDOG_OPEN=popup SUNDOG_OPEN=settings SUNDOG_OPEN=about SUNDOG_OPEN=popup SUNDOG_OPEN=popup ' ]; then
		fail "the check under flatpak run does not pass the start option of each run: $(tr '\n' ' ' <"$flatpak_args")"
	fi
	if [ "$(grep -o -- '--env=LC_ALL=[A-Za-z_]*' "$flatpak_args" | tr '\n' ' ')" != '--env=LC_ALL=eo --env=LC_ALL=pt_BR ' ]; then
		fail "the check under flatpak run does not pass the locale of each translation: $(tr '\n' ' ' <"$flatpak_args")"
	fi
fi

if [ "$failures" -ne 0 ]; then
	exit 1
fi
echo "sway-check-test: the check passes for the applet and fails for broken ones"
