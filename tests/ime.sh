# Use a separate bus and a throwaway Fcitx profile on the private compositor.
[[ $XDG_RUNTIME_DIR == /tmp/yingke-test.* && $WAYLAND_DISPLAY == wayland-1 && $WLR_BACKENDS == headless ]]
swaymsg -q 'input * repeat_delay 3000'
cat >"$base/dbus.conf" <<'DBUS'
<busconfig>
  <type>session</type>
  <listen>unix:tmpdir=/tmp</listen>
  <auth>EXTERNAL</auth>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow receive_sender="*" eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>
DBUS
env -u DBUS_SESSION_BUS_ADDRESS -u DBUS_STARTER_ADDRESS -u FCITX_DBUS_ADDRESS \
    HOME="$base" XDG_CONFIG_HOME="$base/config" XDG_DATA_HOME="$base/data" XDG_CACHE_HOME="$base/cache" \
    dbus-run-session --config-file="$base/dbus.conf" -- bash tests/pinyin.sh "$root"
sleep 1
snap ime-text
if grep -qE '^source=|^catalogue error ' "$log"; then
    echo 'unexpected search during composition or commit'
    exit 1
fi
key Return
sleep 1.5
python3 - "$root"/data/yingke/service-*/library.sqlite3 <<'PY'
import json,sqlite3,sys
with sqlite3.connect(sys.argv[1]) as c:
    record=c.execute("select json from prefs where key='recent'").fetchone()
    assert record and json.loads(record[0])[0]=="你好",record
    print("PASS Fcitx5 Pinyin preedit and commit to search")
PY
