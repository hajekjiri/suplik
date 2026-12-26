"""Smoke test of the released program on Windows, macOS and Linux. For throwaway GitHub Actions machines: it uses the real data folder.

python tools/smoke_test.py PROGRAM VERSION   lets an older PROGRAM update itself to VERSION and waits for it to reopen
Checks the swapped file, thumbnails of 13 photos including HEIC, and the cleanup of the old version. On Linux also plays a video with
the codecs of phones (HEVC and AAC), which the package brings along. Saves screenshots to screenshots/.
"""
import hashlib, json, os, plistlib, shutil, sqlite3, subprocess, sys, time, urllib.request
from pathlib import Path
from PIL import Image, ImageDraw

assert os.environ.get('GITHUB_ACTIONS'), 'For GitHub Actions only, it would overwrite your Šuplík settings.'
program, version = Path(sys.argv[1]).resolve(), sys.argv[2]
system = {'win32': 'windows', 'darwin': 'mac'}.get(sys.platform, 'linux')
data = {'windows': Path(os.environ.get('LOCALAPPDATA', '')), 'mac': Path.home() / 'Library/Application Support', 'linux': Path.home() / '.local/share'}[system] / 'cz.suplik.app'
photos, shots = Path.home() / 'test-photos', Path('screenshots')
for d in (data, photos / 'Dovolená u moře', shots): d.mkdir(parents=True, exist_ok=True)
for i in range(12):
    img = Image.new('RGB', (1600, 1200), (40 + i * 16, 120, 220 - i * 12))
    ImageDraw.Draw(img).ellipse((100 * i, 200, 100 * i + 400, 600), fill='gold')
    img.save(photos / 'Dovolená u moře' / f'IMG_{i}.jpg')
shutil.copy(Path(__file__).parent.parent / 'src-tauri/tests/data/sample.heic', photos / 'Dovolená u moře/iphone.HEIC')
with sqlite3.connect(data / 'suplik.db') as db:
    db.execute('CREATE TABLE settings(key TEXT PRIMARY KEY, value TEXT NOT NULL)')
    db.executemany('INSERT INTO settings VALUES(?,?)', [('folders', json.dumps([str(photos)])), ('onboarded', 'true'), ('min_size', '0')])
db.close()

def wait(what, test, seconds):
    end = time.time() + seconds
    while time.time() < end:
        try:
            if test(): return print('ok:', what, flush=True)
        except (OSError, sqlite3.Error): pass
        time.sleep(1)
    picture('failure')
    sys.exit(f'Timed out: {what}')
def picture(name):
    out = str(shots / f'{system}-{name}.png')
    if system == 'windows':
        from PIL import ImageGrab
        ImageGrab.grab().save(out)
    else: subprocess.run(['screencapture', '-x', out] if system == 'mac' else ['import', '-window', 'root', out], check=False)
def running():
    if system == 'windows':
        return 'True' in subprocess.run(['powershell', '-NoProfile', '-Command', f"[bool](Get-Process | Where-Object {{ $_.Path -eq '{program}' }})"], capture_output=True, text=True).stdout
    return subprocess.run(['pgrep', '-f', 'MacOS/suplik' if system == 'mac' else 'suplik.*--after-update'], capture_output=True).returncode == 0
def thumbs():
    db = sqlite3.connect(data / 'suplik.db')
    try: return db.execute("SELECT count(*), sum(thumb_v <> '') FROM photos WHERE missing = 0").fetchone() == (13, 13)
    finally: db.close()

def video_plays():
    """The sample is red and blue in turns. Both colors on the screen mean that it plays."""
    seen = set()
    for _ in range(10):
        picture('video')
        r, g, b = Image.open(shots / 'linux-video.png').convert('RGB').getpixel((300, 300))
        seen.add('red' if r > 180 > g + b else 'blue' if b > 180 > r + g else '')
        if {'red', 'blue'} <= seen: return True
        time.sleep(.7)

exe = program / 'Contents/MacOS/suplik' if system == 'mac' else program
if system != 'windows': exe.chmod(0o755)
# Errors go to a file, not a pipe: on Windows the reopened program inherits the pipe and reading it would never end.
with open('update.log', 'w+b') as log:
    old = subprocess.Popen([str(exe), '--update', version], stderr=log)
    try: code = old.wait(300)
    except subprocess.TimeoutExpired:
        picture('failure')
        sys.exit('The update did not finish in 5 minutes.')
    log.seek(0)
    if code: sys.exit('Update failed: ' + log.read().decode('utf-8', 'replace'))
if system == 'mac':
    assert plistlib.loads((program / 'Contents/Info.plist').read_bytes())['CFBundleShortVersionString'] == version, 'The program was not swapped.'
    subprocess.run(['codesign', '--verify', '--deep', '--strict', str(program)], check=True)
else:
    url = f"https://github.com/{os.environ['GITHUB_REPOSITORY']}/releases/download/v{version}/update.json"
    want = json.load(urllib.request.urlopen(url))['files'][system]['sha256']
    assert hashlib.sha256(program.read_bytes()).hexdigest() == want, 'The swapped program is not the released file.'
print('ok: program swapped to', version, flush=True)
wait('new version reopened by itself', running, 60)
wait('13 photos with thumbnails', thumbs, 90)
wait('old version cleaned up', lambda: not list(program.parent.glob(f'.{program.name}.*')), 40)
time.sleep(3)
picture('window')
if system == 'linux':
    shutil.copy(Path(__file__).parent.parent / 'src-tauri/tests/data/sample.mp4', photos / 'video.mp4')
    wait('video found', lambda: sqlite3.connect(data / 'suplik.db').execute("SELECT count(*) FROM photos WHERE missing = 0").fetchone() == (14,), 60)
    time.sleep(3)
    window = subprocess.check_output(['xdotool', 'search', '--onlyvisible', '--name', 'plík'], text=True).split()[0]
    # The newest is first: focus it, open it and play it.
    subprocess.run(['xdotool', 'windowfocus', window], check=True)
    for key in ('Right', 'Return', 'space'):
        subprocess.run(['xdotool', 'key', key], check=True)
        time.sleep(2)
    wait('video plays', video_plays, 30)
assert running(), 'Šuplík quit in the meantime.'
