#!/bin/sh
# Demo: validate a spec, preview one frame, list templates, then render
# a short 480p clip. Run from the repo root: ./demo/demo.sh
# Requires a release build: cargo build --release (the GIF must show the
# release binary's size and timings, matching the README benchmark table).
# The full 720p title card takes ~40 s to encode, so the demo renders a
# 1 s 480p clip instead (same pipeline, faster).
BIN="${BIN:-./target/release/kinetictype}"
if [ ! -x "$BIN" ]; then
  echo "building first..."
  cargo build --release --quiet
fi
cd "$(dirname "$0")/.."
echo "\$ kinetictype validate examples/title-card.json"
"$BIN" validate examples/title-card.json
echo
echo "\$ kinetictype preview examples/title-card.json --at 1500 --output /tmp/kt-preview.png"
"$BIN" preview examples/title-card.json --at 1500 --output /tmp/kt-preview.png
echo
echo "\$ kinetictype templates"
"$BIN" templates
echo
echo "\$ kinetictype render examples/demo-clip.json --output /tmp/kt-demo.mp4"
"$BIN" render examples/demo-clip.json --output /tmp/kt-demo.mp4
echo
echo "\$ ffprobe -v error -show_entries stream=codec_name,width,height,duration,nb_frames -of default=noprint_wrappers=1 /tmp/kt-demo.mp4"
ffprobe -v error -show_entries stream=codec_name,width,height,duration,nb_frames -of default=noprint_wrappers=1 /tmp/kt-demo.mp4
