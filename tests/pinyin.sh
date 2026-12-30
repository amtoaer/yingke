#!/usr/bin/env bash
set -euo pipefail
[[ $HOME == /tmp/yingke-test.* && $HOME == "$XDG_RUNTIME_DIR" && $WLR_BACKENDS == headless ]]
mkdir -p "$XDG_CONFIG_HOME/fcitx5"
cat >"$XDG_CONFIG_HOME/fcitx5/profile" <<'PROFILE'
[Groups/0]
Name=Default
Default Layout=us
DefaultIM=pinyin

[Groups/0/Items/0]
Name=keyboard-us
Layout=

[Groups/0/Items/1]
Name=pinyin
Layout=

[GroupOrder]
0=Default
PROFILE
fcitx5 -D --disable all --enable keyboard,dbus,wayland,waylandim,punctuation,pinyin,classicui \
    >"$1/pinyin.log" 2>&1 &
ime=$!
stop_ime(){ kill "$ime" 2>/dev/null || :;wait "$ime" || :; }
trap stop_ime EXIT
for i in {1..60};do
    kill -0 "$ime"
    if fcitx5-remote --check >/dev/null 2>&1; then break; fi
    sleep .1
done
sleep 1.5
wtype -s 100 -M ctrl -s 80 -k k -s 80 -m ctrl -s 100
sleep .8
fcitx5-remote -o || :
fcitx5-remote -s pinyin || :
sleep 1
fcitx5-remote -n || :
# Press and release in one virtual key command. Avoid generating a held key
# when the CPU quota pauses the sender while the compositor is processing it.
wtype -s 160 -k n -s 160 -k i -s 160 -k h -s 160 -k a -s 160 -k o -s 120
sleep .8
grim "$1/ime-compose.png"
wtype -s 100 -k space
sleep .8
