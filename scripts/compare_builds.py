"""Drive the same short stretch of every campaign world in two builds of the
game and say what a change changed.

    python scripts/compare_builds.py OLD.exe NEW.exe [--worlds 7,18]
        [--looks software,opengl,vulkan,traced] [--data-root DIR]

Software and OpenGL are the original's look: there every picture must be the
same to the last pixel. Under Vulkan, traced or not, the picture may change:
old, new and their difference stand side by side in one sheet a look, the most
changed world first. The game must play the same everywhere: every event log
(`--event-log`: positions, damage, sounds, each step of the random numbers)
must be the same line for line. Exits 1 when something that must be the same
is not.

Runs are hidden and silent, in 16 ms steps, OpenGL and software four at a
time and Vulkan one by one, and end by themselves; none is ever stopped, since
a stopped Vulkan run can take the graphics driver with it. A build's runs are
kept in `.tmp/compare/` by its hash and this script's, so an old build runs
once. Needs Pillow.
"""
import argparse
import hashlib
import json
import re
import shutil
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from itertools import zip_longest
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw, ImageStat

REPO = Path(__file__).resolve().parents[1]
KEPT = REPO / '.tmp' / 'compare'
LOOKS = {'software': None, 'opengl': None, 'vulkan': False, 'traced': True}  # path tracing
FRAMES, SHOTS = 330, range(60, 330, 60)
# Drive, shoot, turn, throw and boost: (key, first frame, last frame).
KEYS = [('Up', 20, 330), ('Z', 70, 130), ('Left', 130, 160), ('X', 170, 174),
        ('Right', 190, 235), ('Space', 240, 270), ('Z', 270, 320)]
# The game's own starting words, windowed.
WORDS = [7, 7, 1, 3, 3, 0, 0, 8, 1, 1, 1, 1, 10000, 0, 1, 6, 0,
         0, 0, 16, 1, 10, 6, 1, 1, 0, 0, 2, 1, 15, 0, 1, 1, 192]
# Where in the source an event was made: the line, and the folder of Rust's own library,
# which is another on the machine that builds the releases.
SOURCE_PLACE = re.compile(r'(?<=\.rs):\d+|(?<="at":")[^"]*(?=library\\\\)')
# Two traced runs of one build differ by up to 1 of 255 over 4 x 4 pixels, but
# for the water's ripples seen from below (Tabuchi, world 9), which vary more.
NOISE = 2
IDLE_PRIORITY = 0x4000 if sys.platform == 'win32' else 0  # below normal


def drive(exe, look, world, data_root):
    """One run's folder, made unless kept: `fNNN.png`, `events.jsonl`."""
    out = exe.parent / look / f'{world:02}'
    if (out / 'exit.txt').exists():
        return out
    shutil.rmtree(out, ignore_errors=True)
    out.mkdir(parents=True)
    renderer = look if LOOKS[look] is None else 'vulkan'
    files = {
        'settings.json': {
            'schema': 13, 'native_words': WORDS, 'key_selections': [], 'button_actions': [],
            'display': {'width': 960, 'height': 540}, 'renderer': renderer,
            'modern': {'ray_tracing': bool(LOOKS[look])}, 'controls_hint': False,
        },
        'start.json': {'world': world, 'form': 1, 'hints_seen': 'all'},
        'keys.json': sorted(
            ({'frame': frame, 'key': key, 'pressed': pressed}
             for key, first, last in KEYS for frame, pressed in ((first, True), (last, False))),
            key=lambda press: (press['frame'], press['pressed'])),
    }
    for name, content in files.items():
        (out / name).write_text(json.dumps(content))
    command = [
        exe, '--no-launcher', '--data-root', data_root, '--settings', 'settings.json',
        '--profiles', 'profiles.sav', '--start', 'start.json', '--input-replay', 'keys.json',
        '--renderer', renderer, '--hidden', '--fixed-step-micros', '16000',
        '--frames', str(FRAMES), '--event-log', 'events.jsonl',
    ]
    for frame in SHOTS:
        command += ['--snapshot-at', f'{frame}:f{frame:03}.png']
    with (out / 'out.txt').open('wb') as sink:
        code = subprocess.run(command, cwd=out, stdout=sink, stderr=subprocess.STDOUT,
                              creationflags=IDLE_PRIORITY).returncode
    (out / 'exit.txt').write_text(str(code))
    print(f'  {exe.parent.name} {look} world {world}: exit {code}', flush=True)
    return out


def events(run, exact):
    """The event log without its header and what only tells the builds apart,
    and under Vulkan without the sounds the port adds there."""
    log = run / 'events.jsonl'
    if not log.exists():
        return []
    with log.open(encoding='utf-8') as lines:
        next(lines, None)
        return [SOURCE_PLACE.sub('', line) for line in lines
                if exact or '"ev":"ambience"' not in line]


def picture(path):
    return Image.open(path).convert('RGB')


def compare(old, new, exact):
    """What differs between two runs: a list of faults in what must be the
    same, and the changed pictures as (mean difference of 255, name)."""
    faults, changed = [], []
    if [(run / 'exit.txt').read_text() for run in (old, new)] != ['0', '0']:
        faults.append('a run failed (out.txt)')
    a, b = events(old, exact), events(new, exact)
    first = next((i for i, (x, y) in enumerate(zip_longest(a, b)) if x != y), None)
    if first is not None or not a:
        faults.append(f'events differ from line {first} of {len(a)} on')
    for frame in SHOTS:
        name = f'f{frame:03}.png'
        if not all((run / name).exists() for run in (old, new)):
            faults.append(f'{name} missing')
            continue
        pair = [picture(run / name) for run in (old, new)]
        apart = ImageChops.difference(*(pair if exact else [shot.reduce(4) for shot in pair]))
        if max(most for _, most in apart.getextrema()) > (0 if exact else NOISE):
            changed.append((sum(ImageStat.Stat(apart).mean) / 3, name))
    if exact and changed:
        faults.append(f'{len(changed)} of {len(SHOTS)} pictures differ')
    return faults, changed


def sheet(rows, path):
    """Old, new and eight times their difference, a row a world."""
    width, height = 640, 360
    page = Image.new('RGB', (3 * width, len(rows) * (height + 18)))
    draw = ImageDraw.Draw(page)
    for row, (value, name, world, old, new) in enumerate(rows):
        top = row * (height + 18)
        a, b = picture(old / name), picture(new / name)
        apart = ImageChops.difference(a, b).point(lambda level: min(255, 8 * level))
        draw.text((4, top + 3), f'world {world}, {name}: old | new | difference x8 (mean {value:.2f} of 255)')
        for column, tile in enumerate((a, b, apart)):
            page.paste(tile.resize((width, height)), (column * width, top + 18))
    page.save(path, quality=90)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('old', type=Path)
    parser.add_argument('new', type=Path)
    parser.add_argument('--worlds', type=lambda text: [int(world) for world in text.split(',')], default=range(25))
    parser.add_argument('--looks', type=lambda text: text.split(','), default=list(LOOKS))
    parser.add_argument('--data-root', type=Path, default=REPO / 'retail')
    args = parser.parse_args()
    builds = []
    for source in (args.old, args.new):
        name = hashlib.sha256(source.read_bytes() + Path(__file__).read_bytes()).hexdigest()[:12]
        folder = KEPT / name
        folder.mkdir(parents=True, exist_ok=True)
        # One name for all: the graphics driver keeps its compiled shaders by it.
        builds.append(folder / 'compare-build.exe')
        if not builds[-1].exists():
            shutil.copy2(source, builds[-1])
    data_root = args.data_root.resolve()
    failed = False
    for look in args.looks:
        exact = LOOKS[look] is None
        with ThreadPoolExecutor(4 if exact else 1) as pool:
            runs = [[pool.submit(drive, exe, look, world, data_root) for exe in builds] for world in args.worlds]
        changed = []
        for world, pair in zip(args.worlds, runs):
            old, new = (run.result() for run in pair)
            faults, shots = compare(old, new, exact)
            if shots:
                changed.append((*max(shots), world, old, new))
            for fault in faults:
                failed = True
                print(f'{look}, world {world}: {fault}')
        changed.sort(reverse=True)
        print(f'{look}: pictures the same in {len(runs) - len(changed)} of {len(runs)} worlds')
        if changed:
            path = KEPT / f'{builds[0].parent.name}-{builds[1].parent.name}-{look}.jpg'
            sheet(changed, path)
            print('  ' + ', '.join(f'{world}: {value:.2f}' for value, _, world, _, _ in changed))
            print(f'  {path}')
    print('NOT the same where it must be' if failed else 'The same everywhere it must be')
    return int(failed)


if __name__ == '__main__':
    sys.exit(main())
