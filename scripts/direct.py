"""Start a directed run of the game, or hand one its next orders.

    python scripts/direct.py FOLDER --exe GAME.exe [--start '{"world": 7}']
        [--look traced] [--size 1280x720] [--modern '{...}'] [--show]
    python scripts/direct.py FOLDER ORDER...

The first makes FOLDER with the run's files and starts the game, which holds
still once its level plays. The second gives it orders (`--director`, whose
orders `crates/inf-game/src/director.rs` describes) and prints its answers:

    python scripts/direct.py D:/look '{"do": "objects", "name": "post"}'
    python scripts/direct.py D:/look '{"do": "camera", "from": 3,
        "eye": [0, 400, -900], "look": [0, 100, 0]}' \
        '{"do": "run", "frames": 60, "save": "post.png"}' '{"do": "quit"}'

The game runs hidden and silent (`--show` opens its window), in FOLDER, where
its pictures go. It ends by `quit`, or by itself after ten minutes without
orders; never kill it, since a stopped Vulkan run can take the graphics
driver with it. A script uses `Run` the same way.
"""
import argparse
import json
import subprocess
import sys
import time
from pathlib import Path

from compare_builds import LOOKS, REPO, WORDS


class Run:
    """A directed run in `folder`; with an `exe`, started there."""

    def __init__(self, folder, exe=None, start=None, look='traced', size=(1280, 720),
                 modern=None, data_root=REPO / 'retail', show=False):
        self.folder, self.game = Path(folder).resolve(), None
        self.orders = self.folder / 'orders.jsonl'
        self.answers = self.folder / 'orders.jsonl.out'
        if exe is None:
            return
        self.folder.mkdir(parents=True, exist_ok=True)
        if (self.folder / 'pid').exists() and self.running():
            # An earlier run's game, left waiting, would obey this one's orders.
            with self.orders.open('a') as file:
                file.write('{"do": "quit"}\n')
            while self.running():
                time.sleep(0.2)
        renderer = look if LOOKS[look] is None else 'vulkan'
        settings = {
            'schema': 13, 'native_words': WORDS, 'key_selections': [], 'button_actions': [],
            'display': {'width': size[0], 'height': size[1]}, 'renderer': renderer,
            'modern': {'ray_tracing': bool(LOOKS[look])} | (modern or {}), 'controls_hint': False,
        }
        start = {'form': 1, 'hints_seen': 'all'} | (start or {})
        self.orders.write_text('')
        self.answers.unlink(missing_ok=True)
        (self.folder / 'settings.json').write_text(json.dumps(settings))
        (self.folder / 'start.json').write_text(json.dumps(start))
        command = [
            Path(exe).resolve(), '--no-launcher', '--data-root', Path(data_root).resolve(),
            '--settings', 'settings.json', '--profiles', 'profiles.sav', '--start', 'start.json',
            '--renderer', renderer, '--fixed-step-micros', '16000', '--director', self.orders.name,
        ] + ([] if show else ['--hidden'])
        with (self.folder / 'log.txt').open('wb') as log:
            self.game = subprocess.Popen(command, cwd=self.folder, stdin=subprocess.DEVNULL,
                                         stdout=log, stderr=subprocess.STDOUT)
        (self.folder / 'pid').write_text(f'{self.game.pid} {Path(exe).name}')

    def running(self):
        if self.game is not None:
            return self.game.poll() is None
        pid, name = (self.folder / 'pid').read_text().split(' ', 1)
        if sys.platform != 'win32':
            try:
                return name in Path(f'/proc/{pid}/cmdline').read_text()
            except OSError:
                return False
        listed = subprocess.run(['tasklist', '/FI', f'PID eq {pid}', '/FI', f'IMAGENAME eq {name}', '/NH'],
                                capture_output=True, text=True)
        return pid in listed.stdout.split()

    def ask(self, *orders):
        """Give orders (dicts or JSON) and wait for their answers."""
        lines = [order if isinstance(order, str) else json.dumps(order) for order in orders]
        lines = [' '.join(line.split()) for line in lines]
        if not all(lines):
            raise ValueError('an order is empty')
        # The game answers no blank line.
        given = sum(1 for line in self.orders.read_text(encoding='utf-8').splitlines() if line.strip())
        with self.orders.open('a', encoding='utf-8') as file:
            file.writelines(line + '\n' for line in lines)
        running, look = True, time.monotonic()
        while True:
            if time.monotonic() > look:
                running, look = self.running(), time.monotonic() + 1
            text = self.answers.read_text(encoding='utf-8') if self.answers.exists() else ''
            answers = text[:text.rfind('\n') + 1].splitlines()
            if len(answers) >= given + len(lines):
                return [json.loads(answer) for answer in answers[given:]]
            if not running:
                raise RuntimeError(f'the game ended; see {self.folder / "log.txt"}')
            time.sleep(0.05)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('folder', type=Path)
    parser.add_argument('orders', nargs='*')
    parser.add_argument('--exe', type=Path)
    parser.add_argument('--start', type=json.loads, default={})
    parser.add_argument('--look', choices=LOOKS, default='traced')
    parser.add_argument('--size', type=lambda text: tuple(map(int, text.split('x'))), default=(1280, 720))
    parser.add_argument('--modern', type=json.loads, default={})
    parser.add_argument('--data-root', type=Path, default=REPO / 'retail')
    parser.add_argument('--show', action='store_true')
    args = parser.parse_args()
    run = Run(args.folder, args.exe, args.start, args.look, args.size, args.modern, args.data_root, args.show)
    for order in args.orders:
        answer, = run.ask(order)
        print(json.dumps(answer), flush=True)
        if 'error' in answer:
            return 1
    return 0


if __name__ == '__main__':
    sys.exit(main())
