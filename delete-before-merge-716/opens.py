"""DELETE BEFORE THE MERGE (#716). Opens FILE in the app on a hidden screen, and says whether it goes on working.

python3 delete-before-merge-716/opens.py target/release/notepad-extra /usr/share/X11/xman.help

Needs Linux with xvfb and python3-xlib. The app gets a home folder of its own, so no settings are touched,
and at most 8 GB of memory."""
import os, resource, subprocess, sys, tempfile, time
from Xlib import X, XK, display
from Xlib.ext import xtest

app, file = map(os.path.abspath, sys.argv[1:3])
home = tempfile.TemporaryDirectory()
read, write = os.pipe()
screen = subprocess.Popen(['Xvfb', '-displayfd', str(write), '-noreset', '-screen', '0', '1280x800x24', '-nolisten', 'tcp'],
                          pass_fds=[write], stderr=subprocess.DEVNULL)
os.close(write)
name = ':' + os.fdopen(read).readline().strip()
env = {k: v for k, v in os.environ.items() if k not in ('WAYLAND_DISPLAY', 'WAYLAND_SOCKET')}
env |= {'DISPLAY': name, 'HOME': home.name, 'XDG_CONFIG_HOME': home.name, 'DBUS_SESSION_BUS_ADDRESS': 'unix:path=/nonexistent'}
p = subprocess.Popen([app, file], env=env, preexec_fn=lambda: resource.setrlimit(resource.RLIMIT_AS, (8 * 10**9,) * 2))
try:
    d = display.Display(name)
    windows = []
    while not windows:
        assert p.poll() is None, f'the app has ended: {p.returncode}'
        time.sleep(0.05)
        windows = [w for w in d.screen().root.query_tree().children
                   if w.get_attributes().map_state == X.IsViewable and w.get_geometry().width > 200]
    window = windows[-1]

    def processor():
        numbers = open(f'/proc/{p.pid}/stat').read().rsplit(')', 1)[1].split()
        return (int(numbers[11]) + int(numbers[12])) / os.sysconf('SC_CLK_TCK')

    def picture():
        size = window.get_geometry()
        return window.get_image(0, 0, size.width, size.height, X.ZPixmap, 0xffffffff).data

    for _ in range(4):
        before = processor()
        time.sleep(1)
        pages = int(open(f'/proc/{p.pid}/statm').read().split()[1])
        print(f'processor {(processor() - before) * 100:.0f} %, memory {pages * os.sysconf("SC_PAGE_SIZE") >> 20} MB', flush=True)
    window.set_input_focus(X.RevertToParent, X.CurrentTime)
    before = picture()
    key = d.keysym_to_keycode(XK.string_to_keysym('Next'))
    for event in (X.KeyPress, X.KeyRelease) * 2:
        xtest.fake_input(d, event, key)
    d.sync()
    time.sleep(1)
    print('reacts to Page Down' if picture() != before else 'does NOT react to Page Down')
finally:
    p.kill(), p.wait(), screen.terminate(), screen.wait()
