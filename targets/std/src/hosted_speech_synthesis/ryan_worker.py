"""Private, single-request Piper transport for the hosted Ryan Back."""

import struct
import sys

from piper.voice import PiperVoice, SynthesisConfig

MAXIMUM_TEXT_BYTES = 1024
MAXIMUM_PACKET_BYTES = 8192
MAXIMUM_PCM_BYTES = 1_323_000
SAMPLE_RATE = 22_050
LENGTH = struct.Struct("<I")


def read_exact(source, extent):
    data = source.read(extent)
    if len(data) != extent:
        raise EOFError("truncated Piper request")
    return data


def emit(destination, packet):
    destination.write(LENGTH.pack(len(packet)))
    destination.write(packet)
    destination.flush()


def run(model, source, destination):
    voice = PiperVoice.load(model, use_cuda=False)
    settings = SynthesisConfig(length_scale=1.08, noise_scale=0.40, noise_w_scale=0.40)
    # This initial frame is emitted only after the chosen model is loaded.
    emit(destination, b"")
    while header := source.read(LENGTH.size):
        if len(header) != LENGTH.size:
            raise EOFError("truncated Piper request length")
        (extent,) = LENGTH.unpack(header)
        if extent == 0 or extent > MAXIMUM_TEXT_BYTES:
            raise ValueError("Piper request exceeds its admitted text extent")
        text = read_exact(source, extent).decode("utf-8")
        if not text.strip() or "\0" in text:
            raise ValueError("Piper request has invalid text")
        emitted = 0
        for chunk in voice.synthesize(text, settings):
            if chunk.sample_rate != SAMPLE_RATE or chunk.sample_width != 2 or chunk.sample_channels != 1:
                raise ValueError("Piper produced a different PCM profile")
            pcm = memoryview(chunk.audio_int16_bytes)
            emitted += len(pcm)
            if emitted > MAXIMUM_PCM_BYTES or len(pcm) % 2:
                raise ValueError("Piper reply exceeds its admitted PCM extent")
            for offset in range(0, len(pcm), MAXIMUM_PACKET_BYTES):
                emit(destination, pcm[offset : offset + MAXIMUM_PACKET_BYTES])
        if not emitted:
            raise ValueError("Piper produced no PCM")
        emit(destination, b"")


if __name__ == "__main__":
    run(sys.argv[1], sys.stdin.buffer, sys.stdout.buffer)
