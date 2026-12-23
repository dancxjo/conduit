"""Internal Forebrain/Motherbrain acoustic fixture. No enrollment or saved audio.
Use only with the selected lab devices, an operator and a bounded test run.
The external observer cannot certify a Conduit playback Show.
"""
import argparse
import hashlib
import array
import atexit
import collections
from concurrent.futures import ThreadPoolExecutor
import io
import math
import os
import re
import queue
import socket
import struct
import subprocess as sp
import tempfile
import threading
import time
import wave
from pathlib import Path

parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
mode = parser.add_mutually_exclusive_group(required=True)
mode.add_argument('--authorize-dialogue-audio', action='store_true')
mode.add_argument('--authorize-renewal-audio', action='store_true')
mode.add_argument('--authorize-dialogue-participant', action='store_true')
mode.add_argument('--authorize-listening-participant', action='store_true',
                  help='consenting participant, up to 15 minutes of resident service')
mode.add_argument('--authorize-resident-stream-audio', action='store_true')
mode.add_argument('--authorize-resident-audio', action='store_true')
mode.add_argument('--authorize-room-audio', action='store_true')
mode.add_argument('--authorize-readdress-audio', action='store_true')
mode.add_argument('--authorize-context-audio', action='store_true')
mode.add_argument('--authorize-participant-audio', action='store_true')
parser.add_argument('--recognition-bundle', type=Path,
                    help='explicit whisper-cli, model.bin and matching coverage.bin directory')
parser.add_argument('test_executable')
parser.add_argument('bundle')
parser.add_argument('turns', nargs='?', type=int, choices=(2, 3, 4))
args = parser.parse_args()
resident_stream = args.authorize_resident_stream_audio
listening = args.authorize_listening_participant
renewal = args.authorize_renewal_audio
synthetic_dialogue = args.authorize_dialogue_audio or renewal
dialogue = synthetic_dialogue or args.authorize_dialogue_participant or listening
resident = args.authorize_resident_audio or resident_stream or dialogue
participant = args.authorize_participant_audio or args.authorize_dialogue_participant or listening
readdress = args.authorize_readdress_audio
context_trial = args.authorize_context_audio
if not __debug__ or (args.turns is not None and not args.authorize_participant_audio):
    parser.error('checks required and only participant mode accepts a turn count')
turns = 4 if context_trial or resident_stream or dialogue else 3 if readdress or resident else (args.turns or 2)
test_name = 'microphone_intervals_reach_two'
if renewal:
    turns = 6
    test_name = 'resident_dialogue_renews_after_expiry'
elif listening:
    test_name = 'resident_dialogue_listens_until_service_deadline'
elif dialogue:
    test_name = 'resident_dialogue_routes_each_microphone_turn'
elif resident_stream:
    test_name = 'resident_stream_accepts_another_spoken_turn_after_drain'
elif resident:
    test_name = 'microphone_questions_share_one_resumed_owner_wake'
elif readdress:
    test_name = 'expired_microphone_encounter_accepts_a_fresh_address'
elif participant:
    test_name = 'participant_microphone_reaches_committed'
elif context_trial:
    test_name = 'context_microphone_reaches_four'
import sys
sys.dont_write_bytecode = True
from room_voice import RoomVoice
if not participant:
    from room_return import compare_return, cue_scores, response_frames, verify_response_clock
    if synthetic_dialogue:
        verify_response_clock()
H = Path.home()
root = Path(args.bundle).resolve(strict=True)
voice = H / '.local/share/conduit/pete-forebrain-ryan/en_US-ryan-medium.onnx'
ssh = ['ssh', '-T', '-oBatchMode=yes', '-oConnectTimeout=5', 'motherbrain.local']

def read(f, n):
    b = f.read(n)
    if len(b) != n:
        raise ValueError('early close')
    return b
capture_seconds = 920 if listening else 175 if renewal else 85
# Include owner connection, preparation, capture and drain in one budget.
engine = RoomVoice(root, voice, 45 + 260 + capture_seconds + 95 if resident else 95)
atexit.register(engine.close)

def packets(text):
    # Only the fixture's pronunciation changes. The Face keeps the spelling.
    b = re.sub('\\bOakesworth\\b', 'Oaks worth', text).encode()
    yield from engine.packets(b)

# Only the independent stimulus clips need to be prepared before capture.
def play_reply(audio):
    reference = None if participant else bytearray()
    args = ssh + ['timeout 32 aplay -q --fatal-errors -D plughw:Device,0 -t raw -f S16_LE -r 22050 -c1']
    total = 0
    with sp.Popen(args, stdin=sp.PIPE, bufsize=0) as speaker:
        try:
            for packet in audio:
                if reference is not None:
                    reference.extend(packet)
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
    return total, reference

prompts = ['Hey Pete, what is your full name?', 'Why does ice float in water?']
# Expected words are checked only on output. No cue text enters Chat.
capitals = ('tokyo', 'paris', 'rome', 'berlin')
if context_trial:
    prompts = ['Hey Pete, tell me the capital of Japan.', 'And what about France?',
               'What about Italy?', 'And Germany?']
if readdress:
    prompts = ['Hey Pete. What is the capital of Japan?', 'What is the capital of Spain?',
               'Hey Pete. What is the capital of France?', 'What about Italy?']
if resident:
    prompts = ['Hey Pete, what time is it?', 'What is your full name?',
               'What are you doing right now?']
if resident_stream:
    prompts[2:] = ['Explain rain in three sentences.', 'What about snow?']
if dialogue:
    prompts = ['Hey Pete, what is your full name?', 'Why is the sky blue?',
               'What time is it?', 'What makes clouds white?']
if synthetic_dialogue:
    prompts.insert(0, 'What is your full name?')
if resident:
    prompts.insert(0, 'What time is it?')
if renewal:
    prompts.extend(['What time is it?', 'Hey Pete, what is your full name?', 'What time is it?'])
# Zero-based indices of the cues that should receive an answer. Used only
# by this observer for retrospective alignment and unexpected-reply checks.
reply_cues = (2, 3, 4, 5, 7, 8) if renewal else (2, 3, 4, 5)
# Give quiet consonants enough level at the distant microphone. Limit
# peaks on the independent cue speaker only. Do not alter Pete's output.
def cue_pcm(question):
    source = array.array('h', b''.join(packets(question)))
    return array.array('h', (round(25000 * math.tanh(v / 10000)) for v in source)).tobytes()

cues = [] if participant else [cue_pcm(q) for q in prompts]
print('cue frames', [len(c) // 2 for c in cues], flush=True)
if synthetic_dialogue:
    print('synthetic cue SHA256', [hashlib.sha256(c).hexdigest() for c in cues], flush=True)
recog = H / '.local/share/conduit/pete-forebrain-recognition'
model_name = 'ggml-tiny.en.bin'
if args.recognition_bundle is not None:
    recog = args.recognition_bundle.resolve(strict=True)
    model_name = 'model.bin'
    for name in ('whisper-cli', model_name, 'coverage.bin'):
        if not (recog / name).is_file():
            parser.error(f'incomplete recognition bundle, missing {name}')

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
        return sp.check_output([recog / 'whisper-cli', '-m', recog / model_name, '-f', f'/proc/self/fd/{fd}', '-l', 'en', '-nt', '-np', '-t', '4'], pass_fds=(fd,), stderr=sp.DEVNULL, timeout=15).decode().lower()
    finally:
        os.close(fd)

def phrase_digest(text):
    words = re.findall(r'[A-Za-z0-9]+', text)
    return hashlib.sha256(b''.join(w.lower().encode('ascii') + bytes(1) for w in words)).digest()

digital = []
# Decode the exact synthetic stimulus once before opening the microphone.
# This comparison never selects, retries or supplies words to Chat.
if not participant:
    import numpy as np
    from scipy.signal import resample_poly
    for ordinal, cue in enumerate(cues, 1):
        direct = resample_poly(np.frombuffer(cue, '<i2').astype(float), 320, 441)
        padded = np.pad(direct, (9600, 6400))
        decoded = audit(np.clip(padded, -32768, 32767).astype('<i2').tobytes())
        digital.append(phrase_digest(decoded))
        print('digital cue', ordinal, re.findall('[a-z]+', decoded), flush=True)

mixer = ['amixer', '-q', '-c', 'sofhdadsp', 'sset', 'Speaker']
if not participant:
    before = sp.check_output(['amixer', '-c', 'sofhdadsp', 'sget', 'Speaker'], text=True)
    assert before.count('[64%] [-23.25dB] [on]') == 2
    assert all((len(c) < 2.9 * 44100 for c in cues))
# Tie the private SSH control socket to the lifetime of this capture.
control_dir = tempfile.TemporaryDirectory()
ssh[1:1] = ['-S', control_dir.name + '/capture.sock']
recent = collections.deque(maxlen=360 if resident and not participant else 120)
count = 0
lock = threading.Condition()

def start_capture():
    # Owner workset preparation and fresh Boot recovery need no room audio.
    seconds = capture_seconds
    cap = sp.Popen(ssh[:1] + ['-M'] + ssh[1:] + [f'timeout {seconds + 5} arecord -q --fatal-errors -D plughw:Device,0 -t raw -f S16_LE -r16000 -c1 -d{seconds}'], stdout=sp.PIPE)

    def stop():
        cap.terminate()
        cap.wait(timeout=4)
        control_dir.cleanup()
    atexit.register(stop)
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

# Written only by the single diagnostic worker. Use absolute capture frames,
# never the time at which the asynchronous inspection happened to run.
previous_return = None


def check_return(turn, index, start, end, reference):
    global previous_return
    # Retain only the requested microphone range, including 400 ms of
    # post-roll. Never attribute later samples to an overwritten range.
    end += 4
    with lock:
        if not lock.wait_for(lambda: count >= end, 2) or start < count - len(recent):
            print('acoustic observation unavailable', turn, index, flush=True)
            return
        offset = count - len(recent)
        observed = b''.join(list(recent)[start - offset:end - offset])
    if reference is not None:
        comparison = compare_return(reference, observed)
        if comparison is None:
            print('incomplete comparison window', turn, index, flush=True)
        else:
            forward, reverse, lag = comparison
            aligned = start * 1600 + lag
            if previous_return and previous_return[:2] == (turn, index - 1):
                print('estimated reference gap ms', round((aligned - previous_return[2]) / 16, 1), flush=True)
            previous_return = (turn, index, aligned + (len(reference) // 2 * 320 + 440) // 441)
            print('room return', turn, index, 'forward', round(forward, 3),
                  'reverse', round(reverse, 3), 'offset ms', round(lag / 16, 1), flush=True)
    values = array.array('h', observed)
    scale = min(20, 28000 / max(1, max(map(abs, values))))
    transcript = audit(array.array('h', (int(v * scale) for v in values)).tobytes())
    markers = capitals if context_trial or readdress else ['pete', 'worth', 'ice', 'water', 'dense', 'density', 'float']
    print('acoustic markers', turn, index, [w for w in markers if w in transcript], flush=True)


def inspect_unanswered(ordinal, first, last):
    # A refusal has no playback to trigger check_segments. Keep the same
    # five-second capture bound and never inspect a participant here.
    with lock:
        first = max(first, last - 50)
        offset = count - len(recent)
        if not offset <= first < last <= count:
            print('unavailable cue window', ordinal + 1, flush=True)
            return
        captured = b''.join(list(recent)[first - offset:last - offset])
    print('aligned cue thirds', ordinal + 1, cue_scores(cues[ordinal], captured), flush=True)


cancel_cues = threading.Event()
cue_launch = [None] * len(cues)


def check_launch(ordinal, cursor):
    # This is the observer's launch boundary, not an acoustic receipt.
    # A window closed before launch cannot be evidence for that cue.
    with lock:
        launch = cue_launch[ordinal]
    if launch is None or cursor <= launch:
        raise AssertionError(f'observation ended before cue {ordinal + 1} launch')


def play_cue(i):
    # Cross the former eight-second cutoff on the first context follow-up.
    # The synthetic dialogue also waits beyond the old eight-second
    # address cutoff after two unaddressed observations.
    delayed = (context_trial and i == 1) or (synthetic_dialogue and i == 2)
    if renewal and i == 4:
        # A long spoken explanation plus this pause can exceed 30 seconds
        # from admission while leaving time to recognize the follow-up.
        delay = 23
    elif renewal and i == 6:
        # The encounter expires at 30 seconds. Wait from the next listen
        # after the previous drain, with no signal sent to the owner.
        delay = 32
    else:
        delay = 9.0 if delayed else 0.35
    if cancel_cues.wait(delay):
        return
    try:
        sp.run(mixer + ['--', '-9dB'], check=True, timeout=3)
        # Digital silence left the first ~200 ms at room-noise level on
        # this speaker. Prime only the cue path at -40 dBFS with soft edges.
        lead_in = array.array('h', (
            round(320 * math.sin(2 * math.pi * 460 * k / 22050)
                  * min(1, k / 400, (11024 - k) / 400))
            for k in range(11025)
        )).tobytes()
        with lock:
            if cancel_cues.is_set():
                return
            cue_launch[i] = count
        print('cue launch', i + 1, 'capture blocks', cue_launch[i], flush=True)
        sp.run('aplay -q --fatal-errors -D plughw:CARD=sofhdadsp,DEV=0 -t raw -r22050 -c1 -f S16_LE'.split(), input=lead_in + cues[i], check=True, timeout=5)
    finally:
        sp.run(mixer + ['56'], check=True, timeout=3)

def next_packet(cursor):
    with lock:
        assert lock.wait_for(lambda: count > cursor, 3)
        assert count - cursor <= len(recent)
        raw = recent[cursor - count]
    samples = array.array('h', raw)
    # Fixed input gain avoids using future samples to normalize a window.
    clip = array.array('h', (min(32767, max(-32768, x * 4)) for x in samples))
    return struct.pack('<Q', cursor * 1600) + clip.tobytes()

def resident_reply(c, f, turn, size, overlapping, diagnostics, checks, listen_start, cursor, last_sent):
    first_header = time.monotonic()
    sizes = []
    clauses = []

    def audio():
        nonlocal size
        first = None
        total = 0
        while size:
            index = len(sizes)
            assert index < 32 and 0 < size <= 1024
            text = read(f, size).decode()
            if dialogue and not participant:
                clauses.append(text)
                print('observed clause', turn, index, repr(text), flush=True)
            before = total
            for packet in packets(text):
                if total == before:
                    now = time.monotonic()
                    if first is None:
                        first = now
                        if synthetic_dialogue:
                            print('observer timing ms', turn, 'last input to reply header',
                                  round((first_header - last_sent) * 1000),
                                  'header to first Ryan packet', round((first - first_header) * 1000),
                                  flush=True)
                    # Earliest possible end at nominal sample rate, independent
                    # of transport and device buffering. No playback claim.
                    margin = before / 44100 - (now - first)
                    if margin > 0 and not participant:
                        overlapping.add((turn, index))
                    print('Ryan segment', turn, index, 'lead ms', round(margin * 1000), flush=True)
                total += len(packet)
                assert total <= 1323000
                yield packet
            sizes.append(total - before)
            sequence, successor, size = struct.unpack('<III', read(f, 12))
            assert (sequence, successor) == (turn, len(sizes))

    with lock:
        start = count
        # Keep at most five seconds from this listen for the independent
        # synthetic comparison. Never wait for analysis before playback.
        prompt = None
        if synthetic_dialogue:
            first = max(listen_start, cursor - 50)
            offset = count - len(recent)
            if offset <= first < cursor <= count:
                prompt = b''.join(list(recent)[first - offset:cursor - offset])
    total, reference = play_reply(audio())
    assert sum(sizes) == total and sizes
    with lock:
        end = count
    for index, length in enumerate(sizes):
        c.sendall(struct.pack('<III', turn, index, length))
    if participant:
        return
    while checks and checks[0].done():
        checks.popleft().result()
    if len(checks) < 2:
        checks.append(diagnostics.submit(check_segments, turn, start, end, reference, sizes, prompt, cursor))
    else:
        print('acoustic observation busy', turn, flush=True)
    return ''.join(clauses)


def check_segments(turn, start, end, reference, sizes, prompt, input_end):
    # Search near each nominal onset, allowing for player startup. Compare
    # independent microphone alignments without transcribing a whole turn.
    with lock:
        if not lock.wait_for(lambda: count >= end + 4, 2) or start < count - len(recent):
            print('acoustic observation unavailable', turn, flush=True)
            return
        offset = count - len(recent)
        observed = b''.join(list(recent)[start - offset:end + 4 - offset])
    cursor = 0
    previous_end = None
    for index, length in enumerate(sizes):
        begin = max(0, cursor * 160 // 441 - 3200)
        stop = (cursor + length) * 160 // 441 + 24000
        result = compare_return(reference[cursor:cursor + length], observed[2 * begin:2 * stop])
        cursor += length
        if result is None:
            print('incomplete comparison window', turn, index, flush=True)
            previous_end = None
            continue
        forward, reverse, lag = result
        onset = begin + lag
        if index == 0 and synthetic_dialogue:
            index_in_trial = reply_cues[turn - 1]
            print('aligned cue thirds', index_in_trial + 1, cue_scores(cues[index_in_trial], prompt), flush=True)
            timing = response_frames(cues[index_in_trial], prompt, reference[:length], result,
                                     (start - input_end) * 1600)
            if timing is None:
                print('response timing unavailable', turn, flush=True)
            else:
                tail, response = timing
                print('estimated acoustic response ms', turn, round((tail + response) / 16, 1),
                      'through last input packet', round(tail / 16, 1),
                      'after packet', round(response / 16, 1), flush=True)
        print('room return', turn, index, 'forward', round(forward, 3),
              'reverse', round(reverse, 3), flush=True)
        if previous_end is not None:
            print('estimated reference gap ms', round((onset - previous_end) / 16, 1), flush=True)
        previous_end = onset + length * 160 / 441


def play_and_report(c, header, audio, diagnostics, checks):
    turn, index, _ = struct.unpack('<III', header)
    with lock:
        start = count
    try:
        size, reference = play_reply(iter(lambda: audio.get(timeout=25), None))
    except BaseException:
        c.shutdown(socket.SHUT_RDWR)
        raise
    with lock:
        end = count
    c.sendall(header[:8] + struct.pack('<I', size))
    if participant:
        return
    while checks and checks[0].done():
        checks.popleft().result()
    if len(checks) < 2:
        checks.append(diagnostics.submit(check_return, turn, index, start, end, reference))
    else:
        print('acoustic observation busy', turn, index, flush=True)


# Independent diagnostic reads must not hold the next committed segment.
# One active and one queued observation, each with one bounded reference.
# Microphone PCM stays in the ring until inspection.
with ThreadPoolExecutor(max_workers=1) as stimulus, ThreadPoolExecutor(max_workers=1) as diagnostics, ThreadPoolExecutor(max_workers=1) as speaker, tempfile.TemporaryDirectory() as td, socket.socket(socket.AF_UNIX) as server:
    checks = collections.deque()
    path = td + '/room.sock'
    server.bind(path)
    server.listen()
    server.settimeout(55)
    env = dict(os.environ, CONDUIT_PROOF_ROOM_TURNS=str(turns), CONDUIT_PROOF_ROOM_SOCKET=path, CONDUIT_PROOF_WHISPER_DIR=str(recog), CONDUIT_PROOF_WHISPER_MODEL=model_name, CONDUIT_PROOF_OLLAMA='http://127.0.0.1:11434', CONDUIT_PROOF_OLLAMA_MODEL='gemma3:latest', CONDUIT_PROOF_OLLAMA_MEMORY_MIB='6000')
    env.pop('CONDUIT_PROOF_ROOM_AUDIT', None)
    if listening or renewal:
        env.pop('CONDUIT_PROOF_ROOM_TURNS', None)
    if synthetic_dialogue:
        audit_path = Path(td) / 'observed.bin'
        env['CONDUIT_PROOF_ROOM_AUDIT'] = str(audit_path)
    with sp.Popen([args.test_executable, '--ignored', test_name, '--nocapture', '--test-threads=1'], env=env) as test:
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
                c.settimeout(260 if resident else 55)
                matched = set()
                replies = {}
                active = None
                ambient = set()
                ordinal = -1
                opened = 0
                readings = 0
                reopens = 0
                renewal_checked = False
                cue = None
                replied = False
                overlapping = set()
                while True:
                    h = f.read(12)
                    if not h:
                        break
                    if opened == 0:
                        assert h == bytes(12)
                        c.settimeout(55)
                        start_capture()
                    reopen = h == bytes([254]) * 12
                    if reopen or h == bytes(12):
                        if active is not None:
                            active.result(timeout=35)
                            active = None
                        if reopen:
                            assert (participant or readdress or resident) and opened and not replied
                            if synthetic_dialogue:
                                # A refused interval ending before launch cannot
                                # consume a cue. Preserve the queued stimulus and
                                # continue at the very next microphone block.
                                with lock:
                                    launch = cue_launch[ordinal]
                                if opened > turns or launch is None or cursor <= launch:
                                    if len(ambient) >= 8:
                                        raise AssertionError('room perception budget exhausted')
                                    position = (len(prompts) if opened > turns else ordinal) + len(ambient)
                                    ambient.add(position)
                                    print('Independent perception', position + 1, 'end block', cursor, flush=True)
                                    listen_start = cursor
                                    c.sendall(next_packet(cursor))
                                    last_sent = time.monotonic()
                                    cursor += 1
                                    continue
                                inspect_unanswered(ordinal, listen_start, cursor)
                            assert listening or args.authorize_dialogue_participant or reopens < 2
                            reopens += 1
                        else:
                            assert (listening or opened < turns + int(renewal)) and (opened == 0 or replied)
                            replied = False
                            opened += 1
                            reopens = 0
                        with lock:
                            cursor = count
                            listen_start = count
                        if participant:
                            print('Listening for', 'follow-up' if opened > 1 and not reopen else 'address', flush=True)
                        elif renewal and opened > turns:
                            assert not reopen, 'unexpected observation after final drain'
                            renewal_checked = False
                            quiet_start = time.monotonic()
                            print('Microphone reopened after final drain', flush=True)
                        elif synthetic_dialogue:
                            # Exactly one presentation of each synthetic prompt.
                            # Never resubmit an address after a failed recognition.
                            if reopen:
                                if ordinal >= reply_cues[opened - 1]:
                                    prefix = audit_path.read_bytes()
                                    assert len(prefix) == 32 * (ordinal + len(ambient) + 1)
                                    actual = prefix[-32:]
                                    print('declined cue', ordinal + 1,
                                          'committed', actual != bytes(32),
                                          'room matches prompt', actual == phrase_digest(prompts[ordinal]),
                                          'room matches digital', actual == digital[ordinal], flush=True)
                                    raise AssertionError('expected address or follow-up was declined')
                                cue.result(timeout=5)
                            ordinal += 1
                            renewal_checked = ordinal == reply_cues[opened - 1]
                            cue = stimulus.submit(play_cue, ordinal)
                        elif resident:
                            if reopen:
                                assert opened == 1 and reopens == 1
                                cue.result(timeout=5)
                                renewal_checked = True
                            cue = stimulus.submit(play_cue, opened if renewal_checked else 0)
                        elif readdress:
                            # Leave the second listen quiet until the host requests
                            # another address. A stray question must consume no turn.
                            if cue is not None:
                                cue.result(timeout=5)
                            if opened == 2 and not reopen:
                                quiet_start = cursor
                                cue = None
                            elif opened == 2:
                                assert cursor - quiet_start >= 300
                                cue = stimulus.submit(play_cue, reopens)
                            else:
                                assert not reopen
                                cue = stimulus.submit(play_cue, 0 if opened == 1 else 3)
                        else:
                            cue = stimulus.submit(play_cue, opened - 1)
                    if reopen or h in (bytes(12), bytes([255]) * 12):
                        assert opened
                        c.sendall(next_packet(cursor))
                        last_sent = time.monotonic()
                        cursor += 1
                        continue
                    if synthetic_dialogue and opened <= turns:
                        check_launch(ordinal, cursor)
                    if resident and not participant:
                        assert renewal_checked, 'response before required address'
                    if readdress and opened == 2:
                        assert reopens == 2, 'response before fresh address'
                        renewal_checked = True
                    if not participant:
                        assert cue is not None
                        cue.result(timeout=5)
                    turn, index, size = struct.unpack('<III', h)
                    if turn == 0:
                        assert opened == 1 and not replied and not readings and index == 0 and not context_trial and not readdress
                        readings = 1
                    else:
                        assert turn + readings == opened
                    assert 0 < size <= 1024
                    if dialogue or (resident and turn >= 3):
                        assert index == 0 and not replied and active is None
                        rendered = resident_reply(c, f, turn, size, overlapping, diagnostics, checks, listen_start, cursor, last_sent)
                        if synthetic_dialogue:
                            replies[turn] = rendered
                        replied = True
                        continue
                    text = read(f, size).decode()
                    if (context_trial or readdress) and capitals[turn - 1] in re.findall('[a-z]+', text.lower()):
                        matched.add(turn)
                    reading = turn == 0 or (resident and turn <= 2)
                    print('Face reading' if reading else 'committed', turn, index, 'bytes', size, flush=True)
                    started = time.monotonic()
                    audio = queue.Queue(maxsize=2)
                    # Open the first player concurrently with synthesis. A
                    # successor can prepare one packet before its drain gate.
                    previous = active
                    if previous is None:
                        active = speaker.submit(play_and_report, c, h, audio, diagnostics, checks)
                    for number, packet in enumerate(packets(text)):
                        if number == 0:
                            if previous is not None and not previous.done():
                                overlapping.add((turn, index))
                            print('first Ryan packet ms', round(1000 * (time.monotonic() - started)),
                                  'during previous playback', previous is not None and not previous.done(), flush=True)
                            if previous is not None:
                                previous.result(timeout=35)
                                active = speaker.submit(play_and_report, c, h, audio, diagnostics, checks)
                        audio.put(packet, timeout=25)
                    audio.put(None, timeout=25)
                    replied = True
                if active is not None:
                    active.result(timeout=35)
            if renewal:
                assert opened == turns + 1 and not replied
                print('Final open listen seconds', round(time.monotonic() - quiet_start, 2), flush=True)
            elif listening:
                assert opened > 0
            else:
                assert opened == turns and replied
            status = test.wait(timeout=45 if resident else 5)
            # A routing refusal after the last drain must not hide the
            # independent microphone comparison or count as success.
            if synthetic_dialogue and (status == 0 or audit_path.exists()):
                observed = audit_path.read_bytes()
                audit_path.unlink()
                count = len(prompts) + len(ambient)
                assert len(observed) == 32 * count and len(digital) == len(prompts)
                scheduled = [observed[i * 32:(i + 1) * 32]
                             for i in range(count) if i not in ambient]
                assert len(scheduled) == len(prompts)
                mismatches = []
                for i, prompt in enumerate(prompts):
                    actual = scheduled[i]
                    expected = phrase_digest(prompt)
                    print('cue audit', i + 1, 'digital matches prompt', digital[i] == expected,
                          'room matches prompt', actual == expected,
                          'room matches digital', actual == digital[i], flush=True)
                    if actual != expected:
                        words = re.findall(r'[A-Za-z0-9]+', prompt)
                        missing = [j + 1 for j in range(len(words))
                                   if phrase_digest(' '.join(words[:j] + words[j + 1:])) == actual]
                        print('cue', i + 1, 'matching single-word omission positions', missing, flush=True)
                        mismatches.append(i + 1)
            assert status == 0, f'owner trial exited with status {status}'
            if synthetic_dialogue:
                assert replies[1] == 'My name is Pete Oakesworth.', replies[1]
                assert re.fullmatch(r'It is (?:[1-9]|1[0-2]):[0-5][0-9] [AP]M[.]', replies[3]), replies[3]
                assert 'sky' in replies[2].lower() and 'cloud' in replies[4].lower(), replies
                if renewal:
                    assert replies[5] == replies[1], replies[5]
                    assert re.fullmatch(r'It is (?:[1-9]|1[0-2]):[0-5][0-9] [AP]M[.]', replies[6]), replies[6]
                assert not mismatches, f'committed microphone cue mismatch at {mismatches}'
            if resident_stream:
                assert (3, 1) in overlapping and (3, 2) in overlapping, overlapping
            if readdress:
                assert renewal_checked
            if context_trial or readdress:
                assert matched == set(range(1, turns + 1)), f'expected capital found on turns {sorted(matched)}'
                print('Committed replies with the expected capital:', len(matched), flush=True)
            for check in checks:
                check.result(timeout=20)
        finally:
            cancel_cues.set()
            if test.poll() is None:
                test.kill()

engine.close()
