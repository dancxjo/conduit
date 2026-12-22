"""Single-flight Ryan worker for the external acoustic observer."""
import math
import os
import struct
import subprocess as sp
import time


def exact(stream, size):
    data = stream.read(size)
    if len(data) != size:
        raise EOFError('truncated Ryan output')
    return data


class RoomVoice:
    def __init__(self, root, voice, seconds):
        self.command = [root / 'probe/target/release/tongues-ryan-worker',
                        voice, str(voice) + '.json']
        self.env = dict(os.environ, LD_LIBRARY_PATH=str(root / 'ort'))
        self.deadline = time.monotonic() + seconds
        self.busy = False
        self.worker = None
        self._start()

    def _start(self):
        remaining = math.ceil(self.deadline - time.monotonic())
        if remaining <= 0:
            raise TimeoutError('Ryan observer deadline')
        self.worker = sp.Popen(
            ['timeout', '--kill-after=2', str(remaining), *self.command],
            env=self.env, stdin=sp.PIPE, stdout=sp.PIPE, stderr=sp.DEVNULL)
        try:
            if exact(self.worker.stdout, 4) != bytes(4):
                raise ValueError('Ryan startup failed')
        except BaseException:
            self.close(abort=True)
            raise
        self.completed = 0

    def close(self, abort=False):
        worker, self.worker = self.worker, None
        if worker is None:
            return
        try:
            if abort:
                worker.terminate()
            worker.stdin.close()
            status = worker.wait(timeout=4)
            if status and not abort:
                raise RuntimeError(f'Ryan worker exited with {status}')
        finally:
            worker.stdout.close()
            if worker.poll() is None:
                worker.terminate()
                worker.wait(timeout=5)

    def packets(self, text):
        if self.busy or self.worker is None:
            raise RuntimeError('Ryan worker unavailable')
        if not 0 < len(text) <= 1024:
            raise ValueError('invalid Ryan request size')
        self.busy = True
        try:
            # Match tongues_ryan_worker.rs. Never replay a partial request.
            if self.completed == 32:
                self.close()
                self._start()
            worker = self.worker
            worker.stdin.write(struct.pack('<I', len(text)) + text)
            worker.stdin.flush()
            total = 0
            while True:
                size = int.from_bytes(exact(worker.stdout, 4), 'little')
                if not size:
                    break
                total += size
                if size > 8192 or size % 2 or total > 1323000:
                    raise ValueError('invalid Ryan PCM frame')
                yield exact(worker.stdout, size)
            if not total:
                raise ValueError('empty Ryan response')
            self.completed += 1
        except BaseException:
            self.close(abort=True)
            raise
        finally:
            self.busy = False
