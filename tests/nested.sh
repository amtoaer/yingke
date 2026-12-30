#!/usr/bin/env bash
# Sourced after the enclosing, private Sway session is up.
[[ $XDG_RUNTIME_DIR == /tmp/yingke-test.* && $WAYLAND_DISPLAY == wayland-1 ]]
cat > "$base/config.kdl" <<'KDL'
animations {
    off
}
layout {
    gaps 0
    default-column-width { proportion 1.0; }
    focus-ring { off; }
}
KDL
# Never pass --session. niri is a normal client of our private Wayland display.
niri -c "$base/config.kdl" >"$root/nested-compositor.log" 2>&1 &
nested=$!
for i in {1..150}; do
    kill -0 "$nested" || { tail -6 "$root/nested-compositor.log";exit 1; }
    socket=$(compgen -G "$base/niri.*.sock" |head -1 || :)
    if [[ -n "$socket" && -S "$socket" ]]; then break; fi
    sleep .1
done
test -S "$socket" || { tail -5 "$root/nested-compositor.log";exit 1; }
display=${socket##*/niri.}
display=${display%%.*}
[[ $display != wayland-1 && -S "$base/$display" ]]
export NIRI_SOCKET="$socket" WAYLAND_DISPLAY="$display" XDG_CURRENT_DESKTOP=niri
python3 tests/niri.py "$exe" "$@" >"$root/nested.log" 2>&1 || { tail -9 "$root/nested.log"; exit 1; }
tail -8 "$root/nested.log"
exit 0
