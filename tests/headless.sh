#!/usr/bin/env bash
# Run using scripts/quiet bash tests/headless.sh <binary> <scenario> [file or switches].
set -euo pipefail
exe=$(realpath "$1"); scenario=$2; shift 2
if [[ -n "${SWAY_ROOT:-}" ]]; then
    export PATH="$SWAY_ROOT/usr/bin:$PATH" LD_LIBRARY_PATH="$SWAY_ROOT/usr/lib"
fi
unset DISPLAY WAYLAND_DISPLAY NIRI_SOCKET SWAYSOCK WAYLAND_SOCKET DESKTOP_STARTUP_ID XDG_ACTIVATION_TOKEN XAUTHORITY
root="${TEST_DIR:-$PWD/target/sway}"
mkdir -p "$root"
base=$(mktemp -d /tmp/yingke-test.XXXXXXXX)
export XDG_RUNTIME_DIR="$base" XDG_CACHE_HOME="$root/cache" XDG_DATA_HOME="$root/data" XDG_CONFIG_HOME="$root/config"
export XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=sway
export DBUS_SESSION_BUS_ADDRESS="unix:path=$base/bus" PULSE_SERVER="unix:$base/pulse" PIPEWIRE_REMOTE=isolated-virtual
export WLR_BACKENDS=headless WLR_RENDERER=gles2 WLR_HEADLESS_OUTPUTS=1 WLR_LIBINPUT_NO_DEVICES=1
export YINGKE_METRICS=1 LP_NUM_THREADS=1 MAGICK_THREAD_LIMIT=1
mkdir -p "$XDG_CACHE_HOME" "$XDG_DATA_HOME" "$XDG_CONFIG_HOME"
printf 'font monospace 10\noutput * mode %s\nxwayland disable\ndefault_border none\nseat seat0 fallback true\n' "${MODE:-1280x800}" >"$base/sway.conf"
sway --unsupported-gpu -c "$base/sway.conf" >"$root/sway.log" 2>&1 &
sw=$!
cleanup(){
    if [[ -n ${nested:-} ]]; then kill "$nested" 2>/dev/null || :;wait "$nested" || :;fi
    if [[ -n ${app:-} ]] && kill -0 "$app" 2>/dev/null; then kill "$app" 2>/dev/null || :; wait "$app" || :; fi
    if [[ -n ${DEVICE_PID:-} ]]; then echo >&"${DEVICE[1]}" || :;wait "$DEVICE_PID" || :; fi
    kill "$sw" 2>/dev/null || :; wait "$sw" || :
    rm -rf -- "$base"
}
trap cleanup EXIT
export WAYLAND_DISPLAY=wayland-1 SWAYSOCK="$base/sway-ipc.$UID.$sw.sock"
for i in {1..150}; do [[ -S "$base/wayland-1" && -S "$SWAYSOCK" ]] && break; sleep .1; done
test -S "$SWAYSOCK" && test -S "$base/wayland-1" || { tail -8 "$root/sway.log"; exit 1; }
if [[ $scenario == nested ]]; then source tests/nested.sh; fi
key(){ wtype -s 90 -P "$1" -s 75 -p "$1" -s 80; }
ctrl(){ wtype -s 90 -M ctrl -s 80 -k "$1" -s 80 -m ctrl -s 100; }
click(){
    if [[ -z ${pointer_started:-} ]]; then
        coproc DEVICE { python3 tests/pointer.py "${MODE:-1280x800}"; }
        read -rt 7 -u "${DEVICE[0]}" status
        test "$status" = ready
        pointer_started=1
    fi
    echo "$*" >&"${DEVICE[1]}"
    read -rt 7 -u "${DEVICE[0]}" status
    test "$status" = done
}
snap(){ kill -0 "$app"; grim "$root/$1.png"; }
wait_match(){ local limit=$((SECONDS+$2)); until grep -Eq "$1" "$log"; do if (( SECONDS >= limit )) || ! kill -0 "$app" 2>/dev/null; then echo "Timed out waiting for $1"; tail -8 "$log"; return 1; fi; sleep .2; done; }
# Intercept xdg-open for this isolated test so that it cannot open a real browser.
mkdir -p "$base/bin"
cat > "$base/bin/xdg-open" <<'END'
#!/usr/bin/env bash
if [[ $1 =~ ^https://hongguoduanju\.com/player/[0-9]{6,30}(/v[A-Za-z0-9_-]+)?$ ]]; then
    if [[ -n ${BASH_REMATCH[1]} ]]; then echo "episode" >>"$OUTCOME"; else echo "first" >>"$OUTCOME"; fi
    exit 0
fi
echo unexpected >>"$OUTCOME"
exit 1
END
chmod +x "$base/bin/xdg-open"
export PATH="$base/bin:$PATH" OUTCOME="$root/$scenario.open"
: >"$OUTCOME"
log="$root/$scenario.log"
"$exe" --null-audio "$@" >"$log" 2>&1 &
app=$!
for i in {1..140}; do
    kill -0 "$app" 2>/dev/null || { tail -8 "$log"; exit 1; }
    if swaymsg -t get_tree 2>/dev/null | grep -q 'io.github.amtoaer.Yingke'; then break; fi
    sleep .16
done
sleep 1.2
case "$scenario" in
    home) sleep 14; snap home ;;
    detail) sleep 5; snap detail ;;
    play) for i in {1..160}; do if grep -q 'path=Direct' "$log"; then break; fi; sleep .15; done
        snap play; key i; sleep .8; snap metrics; key i; sleep .5; key Right; sleep 1.2; key space; sleep 1; snap pause ;;
    *) source "tests/$scenario.sh" ;;
esac
swaymsg -q '[app_id="io.github.amtoaer.Yingke"] kill' || :
for i in {1..70}; do if ! kill -0 "$app" 2>/dev/null; then break; fi; sleep .1; done
if kill -0 "$app" 2>/dev/null; then echo "app did not handle close"; tail -5 "$log"; exit 1; fi
wait "$app"; tail -9 "$log"
