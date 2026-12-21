#!/bin/bash
# Render many seeds with the Rust CLI and check every JSON independently.
# usage: scripts/sweep.sh OUTDIR ROADS FIRST_SEED LAST_SEED [JOBS]
# Prints one line per seed (exit code, time, reason on failure), then the checker summary.
set -u
out=$1; n=$2; first=$3; last=$4; jobs=${5:-4}
root=$(cd "$(dirname "$0")/.." && pwd)
cargo build --release -p cli --manifest-path "$root/Cargo.toml" >/dev/null 2>&1 || exit 1
mkdir -p "$out"
one() {
  local n=$1 s=$2 out=$3 root=$4
  local t0=$(date +%s)
  "$root/target/release/cli" --roads "$n" --seed "$s" --svg "$out/r$n-$s.svg" --json "$out/r$n-$s.json" --quiet 2>"$out/r$n-$s.err"
  local code=$?
  echo "roads=$n seed=$s exit=$code $(( $(date +%s) - t0 ))s $(head -c 200 "$out/r$n-$s.err")"
}
export -f one
seq "$first" "$last" | xargs -P "$jobs" -I{} bash -c "one $n {} '$out' '$root'" | sort -t= -k3 -n
python3 -I "$root/scripts/check_output.py" "$out"/r"$n"-*.json | tail -1
