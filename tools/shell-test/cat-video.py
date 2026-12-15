#!/usr/bin/env python3
"""Turns a recording of the cat-video scenario into the website's video.

Usage:
  KAIRO_CAT_CHARACTER=chiku KAIRO_TEST_CONFIG='...' tools/shell-test/run.sh cat-video <workdir>
  tools/shell-test/cat-video.py <workdir> website/public/shots/kairo-cat.mp4

Plays at the speed it was recorded; writes the .mp4 and a poster frame,
the same name with .webp, beside it.
"""
import json
from PIL import Image
import pathlib
import subprocess
import sys
import tempfile

shots = pathlib.Path(sys.argv[1]) / "shots"
out = pathlib.Path(sys.argv[2])
times = json.loads((shots / "rec.json").read_text())["times"]
frames = [shots / f"rec-{n}.png" for n in range(len(times))]
with tempfile.NamedTemporaryFile("w", suffix=".txt", delete=False) as listing:
    for n, frame in enumerate(frames):
        duration = (times[n + 1] - times[n]) / 1000 if n + 1 < len(frames) else 0.1
        listing.write(f"file '{frame}'\nduration {duration:.4f}\n")
    # The concat demuxer drops the last entry's duration without a repeat.
    listing.write(f"file '{frames[-1]}'\n")
# Frame what the cat covers (and its bubbles), not the whole empty strip.
box = None
for frame in frames[::5]:
    b = Image.open(frame).convert("L").point(lambda v: 255 if v > 12 else 0).getbbox()
    if b:
        box = b if box is None else (min(box[0], b[0]), min(box[1], b[1]), max(box[2], b[2]), max(box[3], b[3]))
width, height = Image.open(frames[0]).size
x0, x1 = max(0, box[0] - 48), min(width, box[2] + 48)
crop = f"crop={(x1 - x0) // 2 * 2}:{height}:{x0}:0"
subprocess.run(["ffmpeg", "-loglevel", "error", "-y", "-f", "concat", "-safe", "0", "-i", listing.name,
                "-vf", f"{crop},fps=30,format=yuv420p", "-c:v", "libx264", "-crf", "24", "-preset", "slow",
                "-movflags", "+faststart", "-an", str(out)], check=True)
subprocess.run(["ffmpeg", "-loglevel", "error", "-y", "-i", str(frames[len(frames) // 8]),
                "-vf", crop, "-quality", "85", str(out.with_suffix(".webp"))], check=True)
print(f"{out}: {len(frames)} frames over {times[-1] / 1000:.1f}s")
