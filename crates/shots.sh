#!/bin/sh
# Render a contact sheet of seeds to target/out: crates/shots.sh ROADS SEED...
set -e
cd "$(dirname "$0")/.."
n=$1; shift
mkdir -p target/out
for s in "$@"; do
  ./target/release/cli --roads "$n" --seed "$s" --svg "target/out/$n-$s.svg" --json "target/out/$n-$s.json" --stats
  rsvg-convert -w 1000 "target/out/$n-$s.svg" -o "target/out/$n-$s.png" &
done
wait
