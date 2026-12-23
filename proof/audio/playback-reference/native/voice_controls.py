"""Device-free Tongues controls. Emit only synthetic 16 kHz S16LE clips."""
import argparse
from pathlib import Path
import numpy as np
from scipy.signal import resample_poly
from room_voice import RoomVoice

first = (
    "The old oak tree stands beside the winding country road.",
    "A small green boat crossed the lake before the sun came up.",
    "My favorite book is on the shelf above the kitchen table.",
    "Where did you leave the blue notebook and the yellow pencil?",
    "The morning train arrives at the station just before sunrise.",
    "Can you explain why the leaves change color in the autumn?",
)
second = (
    "Some of the brightest stars appear just after the sun goes down.",
    "How many different instruments can you hear in this recording?",
    "We packed a few sandwiches before walking through the forest.",
    "Tomorrow the children will visit the museum across the river.",
    "Which ingredients should I buy to make a loaf of bread?",
    "The path around the garden was covered with little white stones.",
)
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("bundle", type=Path)
parser.add_argument("voices", type=Path)
parser.add_argument("target", type=Path)
parser.add_argument("--second", action="store_true")
args = parser.parse_args()
sentences = second if args.second else first
root, voices, target = args.bundle.resolve(), args.voices.resolve(), args.target
with target.open('xb') as output:
    for name in ('ryan-medium', 'amy-medium', 'ljspeech-high'):
        voice = RoomVoice(root, voices / f'en_US-{name}.onnx', 90)
        try:
            for sentence in sentences:
                text = sentence + " Please take a moment to think about it."
                pcm = np.frombuffer(b''.join(voice.packets(text.encode())), '<i2')
                clip = resample_poly(pcm.astype(float), 320, 441)
                if len(clip) < 40000:
                    raise ValueError(f'short synthetic clip {name}: {len(clip)}')
                output.write(np.rint(clip[:40000]).clip(-32768, 32767).astype('<i2').tobytes())
        finally:
            voice.close()
