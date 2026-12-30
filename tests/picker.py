#!/usr/bin/env python3
"""Return one test playlist on a private session bus on the isolated desktop only."""
import os
from pathlib import Path
import signal
import subprocess
import sys
from tempfile import TemporaryDirectory

import dbus
import dbus.service
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib

runtime = Path(os.environ["XDG_RUNTIME_DIR"])
assert runtime.parent == Path("/tmp") and runtime.name.startswith("yingke-test.")
assert os.environ.get("DBUS_SESSION_BUS_ADDRESS") == f"unix:path={runtime}/bus"
assert os.environ.get("WLR_BACKENDS") == "headless"
assert os.environ.get("WAYLAND_DISPLAY") == "wayland-1"
assert "--offline" in sys.argv and "--null-audio" in sys.argv
clip = Path("samples/连播测试.m3u").resolve(strict=True).as_uri()
DBusGMainLoop(set_as_default=True)
loop = GLib.MainLoop()

class Request(dbus.service.Object):
    @dbus.service.signal("org.freedesktop.portal.Request", signature="ua{sv}")
    def Response(self, status, options):
        pass

    def answer(self):
        self.Response(0, {"uris": dbus.Array([clip], signature="s")})
        print("PASS file chooser returned test playlist", flush=True)
        return False

class Portal(dbus.service.Object):
    @dbus.service.method("org.freedesktop.DBus.Properties", in_signature="ss", out_signature="v")
    def Get(self, interface, name):
        if (interface, name) == ("org.freedesktop.portal.FileChooser", "version"):
            return dbus.UInt32(4)
        raise dbus.exceptions.DBusException("Unsupported property")

    @dbus.service.method("org.freedesktop.portal.FileChooser", in_signature="ssa{sv}",
                         out_signature="o", sender_keyword="sender")
    def OpenFile(self, parent, title, options, sender=None):
        assert title == "关联获准使用的本地片源" and not options.get("directory")
        tag = sender.lstrip(":").replace(".", "_")
        path = f"/org/freedesktop/portal/desktop/request/{tag}/{options['handle_token']}"
        self.request = Request(bus, path)
        GLib.timeout_add(120, self.request.answer)
        return dbus.ObjectPath(path)

def stop(process):
    if process.poll() is None:
        process.terminate()
        try:
            process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()

with TemporaryDirectory(dir=runtime) as work:
    config = Path(work) / "bus.conf"
    config.write_text(f"""<busconfig>
      <type>session</type><listen>unix:path={runtime}/bus</listen><auth>EXTERNAL</auth>
      <policy context="default"><allow send_destination="*"/><allow receive_sender="*"/>
      <allow own="org.freedesktop.portal.Desktop"/></policy></busconfig>""")
    daemon = subprocess.Popen(["dbus-daemon","--nofork","--print-address=1",
                               f"--config-file={config}"], stdout=subprocess.PIPE, text=True)
    try:
        address = daemon.stdout.readline().strip()
        assert address.startswith(f"unix:path={runtime}/bus")
        bus = dbus.bus.BusConnection(address)
        name = dbus.service.BusName("org.freedesktop.portal.Desktop", bus=bus, do_not_queue=True)
        portal = Portal(bus, "/org/freedesktop/portal/desktop")
        app = subprocess.Popen([os.environ["TEST_PLAYER"], *sys.argv[1:]])
        try:
            def check_exit():
                if app.poll() is not None:
                    loop.quit()
                    return False
                return True
            signal.signal(signal.SIGTERM, lambda *_: loop.quit())
            GLib.timeout_add(90, check_exit)
            loop.run()
        finally:
            stop(app)
    finally:
        stop(daemon)
sys.exit(app.returncode)
