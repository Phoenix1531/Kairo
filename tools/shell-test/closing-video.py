#!/usr/bin/env python3
"""Turns a recording of the closing scenario into the website's effect videos.

Usage:
  KAIRO_CLOSING_RECORD=1 tools/shell-test/run.sh closing <workdir>
  tools/shell-test/closing-video.py <workdir> website/public/shots/closing-effect

The scenario slows each effect down so the screenshots keep up; here the
window shows still for LEAD_MS and the effect plays over PLAY_MS: slower than
in use, or in a small looping tile it's over before you've seen it. Writes
<effect>.mp4 and a poster frame, <effect>.webp, for each.
"""
import json
import pathlib
import subprocess
import sys
import tempfile

EFFECTS = ["fire", "dissolve", "pixelate", "tv", "glide"]
PLAY_MS = 2500
LEAD_MS = 600  # the window as it is, before it closes
HOLD_MS = 400  # the empty spot after the close, before the loop restarts

shots = pathlib.Path(sys.argv[1]) / "shots"
out = pathlib.Path(sys.argv[2])
out.mkdir(parents=True, exist_ok=True)

for effect in EFFECTS:
    rec = json.loads((shots / f"rec-{effect}.json").read_text())
    closed, scale = rec["closedAt"], PLAY_MS / rec["durationMs"]
    # Frames before the close collapse into the lead; the rest play scaled.
    shown = [LEAD_MS * t / closed if t <= closed else LEAD_MS + (t - closed) * scale for t in rec["times"]]
    frames = [shots / f"rec-{effect}-{n}.png" for n in range(len(shown))]
    with tempfile.NamedTemporaryFile("w", suffix=".txt", delete=False) as listing:
        for n, frame in enumerate(frames):
            last = n + 1 == len(frames)
            duration = HOLD_MS / 1000 if last else (shown[n + 1] - shown[n]) / 1000
            listing.write(f"file '{frame}'\nduration {duration:.4f}\n")
        # The concat demuxer drops the last entry's duration without a repeat.
        listing.write(f"file '{frames[-1]}'\n")
    subprocess.run(
        ["ffmpeg", "-y", "-loglevel", "error", "-f", "concat", "-safe", "0", "-i", listing.name,
         "-vf", "fps=30,format=yuv420p", "-c:v", "libx264", "-crf", "26", "-preset", "slow",
         "-movflags", "+faststart", "-an", str(out / f"{effect}.mp4")],
        check=True)
    # Poster: a third of the way into the effect.
    third = closed + rec["durationMs"] / 3
    poster = frames[min(range(len(frames)), key=lambda n: abs(rec["times"][n] - third))]
    subprocess.run(["ffmpeg", "-y", "-loglevel", "error", "-i", str(poster), "-quality", "82",
                    str(out / f"{effect}.webp")], check=True)
    pathlib.Path(listing.name).unlink()
    print(effect, len(frames), "frames")
