"""Internal Forebrain/Motherbrain acoustic fixture. No enrollment or saved audio.
Use only with the selected lab devices, an operator and a bounded test run.
The external observer cannot certify a Conduit playback Show.
"""
import array
import atexit
import collections
from concurrent.futures import ThreadPoolExecutor
import io
import math
import os
import re
import socket
import struct
import subprocess as sp
import sys
import tempfile
import threading
import time
import wave
from pathlib import Path

turns = 2
if len(sys.argv) == 5 and sys.argv[1] == '--authorize-participant-audio' and sys.argv[4] in ('3', '4'):
    turns = int(sys.argv.pop())
if not __debug__ or len(sys.argv) != 4 or sys.argv[1] not in ('--authorize-room-audio', '--authorize-participant-audio'):
    raise SystemExit('expected (--authorize-room-audio | --authorize-participant-audio) TEST_EXECUTABLE TONGUES_BUNDLE')
participant = sys.argv[1] == '--authorize-participant-audio'
test_name = 'participant_microphone_reaches_committed' if participant else 'microphone_intervals_reach_two'
H = Path.home()
root = Path(sys.argv[3]).resolve(strict=True)
voice = H / '.local/share/conduit/pete-forebrain-ryan/en_US-ryan-medium.onnx'
ssh = ['ssh', '-T', '-oBatchMode=yes', '-oConnectTimeout=5', 'motherbrain.local']

def read(f, n):
    b = f.read(n)
    if len(b) != n:
        raise ValueError('early close')
    return b
engine = sp.Popen(['timeout', '95', root / 'probe/target/release/tongues-ryan-worker', voice, str(voice) + '.json'], env=dict(os.environ, LD_LIBRARY_PATH=str(root / 'ort')), stdin=sp.PIPE, stdout=sp.PIPE, stderr=sp.DEVNULL)
atexit.register(engine.terminate)
assert read(engine.stdout, 4) == bytes(4)

def packets(text):
    # Only the fixture's pronunciation changes. The Face keeps the spelling.
    b = re.sub('\\bOakesworth\\b', 'Oaks worth', text).encode()
    assert 0 < len(b) <= 1024
    engine.stdin.write(struct.pack('<I', len(b)) + b)
    engine.stdin.flush()
    total = 0
    while True:
        n = int.from_bytes(read(engine.stdout, 4), 'little')
        if n == 0:
            break
        total += n
        assert n <= 8192 and n % 2 == 0 and total <= 1323000
        yield read(engine.stdout, n)
    assert total

# Only the two independent stimulus clips need to be prepared before capture.
def play_reply(text):
    args = ssh + ['timeout 32 aplay -q --fatal-errors -D plughw:Device,0 -t raw -f S16_LE -r 22050 -c1']
    total = 0
    started = time.monotonic()
    with sp.Popen(args, stdin=sp.PIPE, bufsize=0) as speaker:
        try:
            for packet in packets(text):
                if not total:
                    print('first Ryan packet ms', round(1000 * (time.monotonic() - started)), flush=True)
                view = memoryview(packet)
                while view:
                    written = speaker.stdin.write(view)
                    if not written:
                        raise BrokenPipeError('speaker stopped consuming PCM')
                    total += written
                    view = view[written:]
            speaker.stdin.close()
            if speaker.wait(timeout=35) != 0:
                raise RuntimeError('speaker failed before drain')
        finally:
            if speaker.poll() is None:
                speaker.kill()
    return total

prompts = ['Hey Pete, what is your full name?', 'Why does ice float in water?']
# Give quiet consonants enough level at the distant microphone. Limit
# peaks on the independent cue speaker only. Do not alter Pete's output.
def cue_pcm(question):
    source = array.array('h', b''.join(packets(question)))
    return array.array('h', (round(25000 * math.tanh(v / 10000)) for v in source)).tobytes()

cues = [] if participant else [cue_pcm(q) for q in prompts]
print('cue frames', [len(c) // 2 for c in cues], flush=True)
recog = H / '.local/share/conduit/pete-forebrain-recognition'

def audit(pcm):
    f = io.BytesIO()
    with wave.open(f, 'wb') as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(16000)
        w.writeframes(pcm)
    fd = os.memfd_create('room')
    os.write(fd, f.getvalue())
    os.lseek(fd, 0, 0)
    try:
        return sp.check_output([recog / 'whisper-cli', '-m', recog / 'ggml-tiny.en.bin', '-f', f'/proc/self/fd/{fd}', '-l', 'en', '-nt', '-np', '-t', '4'], pass_fds=(fd,), stderr=sp.DEVNULL, timeout=15).decode().lower()
    finally:
        os.close(fd)
mixer = ['amixer', '-q', '-c', 'sofhdadsp', 'sset', 'Speaker']
if not participant:
    before = sp.check_output(['amixer', '-c', 'sofhdadsp', 'sget', 'Speaker'], text=True)
    assert before.count('[64%] [-23.25dB] [on]') == 2
    assert all((len(c) < 2.9 * 44100 for c in cues))
# Tie the private SSH control socket to the lifetime of this capture.
control_dir = tempfile.TemporaryDirectory()
ssh[1:1] = ['-S', control_dir.name + '/capture.sock']
cap = sp.Popen(ssh[:1] + ['-M'] + ssh[1:] + ['timeout 90 arecord -q --fatal-errors -D plughw:Device,0 -t raw -f S16_LE -r16000 -c1 -d85'], stdout=sp.PIPE)

def stop():
    cap.terminate()
    cap.wait(timeout=4)
    control_dir.cleanup()
atexit.register(stop)
recent = collections.deque(maxlen=120)
count = 0
lock = threading.Condition()

def receive():
    global count
    while True:
        block = cap.stdout.read(3200)
        if len(block) != 3200:
            return
        with lock:
            count += 1
            recent.append(block)
            lock.notify_all()
threading.Thread(target=receive, daemon=True).start()
with lock:
    assert lock.wait_for(lambda: count > 0, 5)

def check_return(turn, index, start, end):
    # Retain only the requested microphone range, including 400 ms of
    # post-roll. Never attribute later samples to an overwritten range.
    end += 4
    with lock:
        if not lock.wait_for(lambda: count >= end, 2) or start < count - len(recent):
            print('acoustic observation unavailable', turn, index, flush=True)
            return
        offset = count - len(recent)
        observed = b''.join(list(recent)[start - offset:end - offset])
    values = array.array('h', observed)
    scale = min(20, 28000 / max(1, max(map(abs, values))))
    transcript = audit(array.array('h', (int(v * scale) for v in values)).tobytes())
    markers = ['pete', 'worth', 'ice', 'water', 'dense', 'density', 'float']
    print('acoustic markers', turn, index, [w for w in markers if w in transcript], flush=True)


def play_cue(i):
    time.sleep(0.35)
    try:
        sp.run(mixer + ['--', '-9dB'], check=True)
        # Digital silence left the first ~200 ms at room-noise level on
        # this speaker. Prime only the cue path at -40 dBFS with soft edges.
        lead_in = array.array('h', (
            round(320 * math.sin(2 * math.pi * 460 * k / 22050)
                  * min(1, k / 400, (11024 - k) / 400))
            for k in range(11025)
        )).tobytes()
        sp.run('aplay -q --fatal-errors -D plughw:CARD=sofhdadsp,DEV=0 -t raw -r22050 -c1 -f S16_LE'.split(), input=lead_in + cues[i], check=True, timeout=5)
    finally:
        sp.run(mixer + ['56'], check=True)

def next_packet(cursor):
    with lock:
        assert lock.wait_for(lambda: count > cursor, 3)
        assert count - cursor <= len(recent)
        raw = recent[cursor - count]
    samples = array.array('h', raw)
    # Fixed input gain avoids using future samples to normalize a window.
    clip = array.array('h', (min(32767, max(-32768, x * 4)) for x in samples))
    return struct.pack('<Q', cursor * 1600) + clip.tobytes()

# Independent diagnostic reads must not hold the next committed segment.
# Keep at most one active and one queued observation, with no PCM in the queue.
with ThreadPoolExecutor(max_workers=1) as diagnostics, tempfile.TemporaryDirectory() as td, socket.socket(socket.AF_UNIX) as server:
    checks = collections.deque()
    path = td + '/room.sock'
    server.bind(path)
    server.listen()
    server.settimeout(55)
    env = dict(os.environ, CONDUIT_PROOF_ROOM_TURNS=str(turns), CONDUIT_PROOF_ROOM_SOCKET=path, CONDUIT_PROOF_WHISPER_DIR=str(recog), CONDUIT_PROOF_OLLAMA='http://127.0.0.1:11434', CONDUIT_PROOF_OLLAMA_MODEL='gemma3:latest', CONDUIT_PROOF_OLLAMA_MEMORY_MIB='6000')
    with sp.Popen([sys.argv[2], '--ignored', test_name, '--nocapture', '--test-threads=1'], env=env) as test:
        try:
            server.settimeout(0.4)
            deadline = time.monotonic() + 45
            while test.poll() is None and time.monotonic() < deadline:
                try:
                    c, _ = server.accept()
                    break
                except socket.timeout:
                    pass
            else:
                raise RuntimeError('no connection')
            with c, c.makefile('rb') as f:
                c.settimeout(55)
                opened = 0
                reopens = 0
                replied = False
                while True:
                    h = f.read(12)
                    if not h:
                        break
                    reopen = h == bytes([254]) * 12
                    if reopen or h == bytes(12):
                        if reopen:
                            assert participant and opened == 1 and not replied and reopens < 2
                            reopens += 1
                        else:
                            assert opened < turns and (opened == 0 or replied)
                            replied = False
                            opened += 1
                        with lock:
                            cursor = count
                        if participant:
                            print('Listening for', 'follow-up' if opened > 1 else 'address', flush=True)
                        else:
                            cue = threading.Thread(target=play_cue, args=(opened - 1,))
                            cue.start()
                    if reopen or h in (bytes(12), bytes([255]) * 12):
                        assert opened
                        c.sendall(next_packet(cursor))
                        cursor += 1
                        continue
                    if not participant:
                        cue.join(timeout=5)
                        assert not cue.is_alive()
                    turn, index, size = struct.unpack('<III', h)
                    assert turn == opened and 0 < size <= 1024
                    text = read(f, size).decode()
                    print('committed', turn, index, 'bytes', size, flush=True)
                    with lock:
                        output_start = count
                    pcm_bytes = play_reply(text)
                    replied = True
                    with lock:
                        output_end = count
                    c.sendall(h[:8] + struct.pack('<I', pcm_bytes))
                    if participant:
                        continue
                    while checks and checks[0].done():
                        checks.popleft().result()
                    if len(checks) < 2:
                        checks.append(diagnostics.submit(check_return, turn, index, output_start, output_end))
                    else:
                        print('acoustic observation busy', turn, index, flush=True)
            assert opened == turns and replied
            assert test.wait(timeout=5) == 0
            for check in checks:
                check.result(timeout=20)
        finally:
            if test.poll() is None:
                test.kill()
