#!/bin/bash
# Run the bake-off, one model at a time. Start this from your own terminal.
#   ./bakeoff/run.sh 2 --smoke    cheap check that every model starts and can build
#   ./bakeoff/run.sh 2            the real thing, round 2
# Round 1: four models, all from the same commit. Round 2: two finalists, each from its own round 1 entry (a tag).
# Settings (environment): MODELS, EFFORT, BUDGET, OUT, PLAN, BASE (a commit, or "own"), TMP_ROOT
set -euo pipefail
# claude exits normally on Ctrl-C, so without this the next model would start.
trap 'echo "Cancelled." >&2; exit 130' INT TERM

HERE="$(cd "$(dirname "$0")" && pwd)"
SOURCE="$(git -C "$HERE" rev-parse --show-toplevel)"
ROUND="${1:-}"
case "$ROUND" in
  1)
    MODELS="${MODELS:-claude-opus-5-6 claude-opus-5-5 claude-sonnet-5-6 claude-sonnet-5-5}"
    BASE="${BASE:-b5e52d6}"; PREFIX=bakeoff/ ;;
  2)
    MODELS="${MODELS:-claude-opus-5-6 claude-sonnet-5-6}"
    BASE="${BASE:-own}"; PREFIX=bakeoff/round-2- ;;
  *) echo "usage: $0 1|2 [--smoke]" >&2; exit 64 ;;
esac
shift
EFFORT="${EFFORT:-medium}"
BUDGET="${BUDGET:-25}"
PLAN="${PLAN:-$HERE/round-1/PLAN.md}"
PROMPT="$(cat "$HERE/round-$ROUND/PROMPT.md")"
KIND="round$ROUND"

case "${1:-}" in
  "") ;;
  --smoke)
    KIND="smoke$ROUND"
    BUDGET=1
    PROMPT="This is a setup check. Run 'cargo init --lib --name smoke smoke', then in smoke/ run 'cargo add serde_json' and 'cargo build'. Write the word ok to \$TMPDIR/smoke.txt. Commit the smoke folder. Reply OK if every command succeeded; otherwise quote the error. Do nothing else."
    ;;
  *) echo "usage: $0 1|2 [--smoke]" >&2; exit 64 ;;
esac

for tool in claude cargo git python3 rsvg-convert; do
  command -v "$tool" >/dev/null || { echo "missing: $tool" >&2; exit 1; }
done
[ -f "$PLAN" ] || { echo "plan not found: $PLAN (set PLAN=...)" >&2; exit 1; }

OUT="${OUT:-$HOME/workspace/spaghetti-bakeoff/$KIND-$(date +%Y%m%d-%H%M%S)}"
[ ! -e "$OUT" ] || { echo "already exists: $OUT" >&2; exit 1; }
base_of() {  # the starting commit for one model
  local ref="$BASE"
  [ "$ref" != own ] || ref="bakeoff/${1#claude-}"
  git -C "$SOURCE" rev-parse --verify --quiet "$ref^{commit}" || { echo "no such commit: $ref" >&2; return 1; }
}
for model in $MODELS; do base_of "$model" > /dev/null; done
mkdir -p "$OUT"
# Freeze the inputs so a later edit to the plan can't reach only some of the models.
cp "$PLAN" "$OUT/PLAN.md"
printf '%s\n' "$PROMPT" > "$OUT/PROMPT.md"

# Shuffle, so no model always goes first.
ORDER="$(python3 -c 'import random,sys; m=sys.argv[1:]; random.shuffle(m); print(" ".join(m))' $MODELS)"
{
  for model in $MODELS; do echo "base $model=$(base_of "$model")"; done; echo "order=$ORDER"; echo "effort=$EFFORT"; echo "budget_usd=$BUDGET"
  echo "claude=$(claude --version)"; echo "cargo=$(cargo --version)"
} > "$OUT/settings.txt"
echo "Results: $OUT"
echo "Order:   $ORDER"

for model in $ORDER; do
  dir="$OUT/$model"
  repo="$dir/repo"
  mkdir -p "$repo"
  # Fetch only the starting commit's history: no remote, no other branches, no bakeoff/ folder.
  git -C "$repo" init -q
  git -C "$repo" fetch -q "$SOURCE" "$(base_of "$model")"
  git -C "$repo" checkout -q -b "$PREFIX${model#claude-}" FETCH_HEAD
  cp "$OUT/PLAN.md" "$repo/PLAN.md"
  grep -qx '.cargo-home/' "$repo/.gitignore" || printf '\ntarget/\n.cargo-home/\n' >> "$repo/.gitignore"
  git -C "$repo" add PLAN.md .gitignore
  git -C "$repo" commit -q --allow-empty -m "Bake-off round $ROUND starting point"
  git -C "$repo" rev-parse HEAD > "$dir/start-commit"

  # A temp folder of its own, so models can't trip over each other's files.
  scratch="$(mktemp -d "${TMP_ROOT:-/tmp}/bakeoff.XXXXXX")"
  echo "$scratch" > "$dir/tmp-path"

  echo "== $model started $(date '+%H:%M:%S')"
  start="$(date +%s)"
  status=0
  ( cd "$repo"
    CLAUDE_CODE_DISABLE_AUTO_MEMORY=1 CARGO_HOME="$repo/.cargo-home" CLAUDE_CODE_TMPDIR="$scratch" \
      caffeinate -i claude -p "$PROMPT" \
        --model "$model" --effort "$EFFORT" --max-budget-usd "$BUDGET" \
        --permission-mode auto --permission-prompts none --strict-mcp-config \
        --output-format stream-json --verbose \
        < /dev/null > "$dir/transcript.jsonl" 2> "$dir/stderr.log"
  ) || status=$?
  echo "$status" > "$dir/exit-code"
  echo "$(( $(date +%s) - start ))" > "$dir/wall-seconds"
  git -C "$repo" status --porcelain > "$dir/uncommitted.txt"
  echo "== $model finished $(date '+%H:%M:%S') (exit $status)"
  python3 "$HERE/score.py" --usage-only "$dir"
done

case "$KIND" in
  round1) echo "Next: python3 '$HERE/score.py' '$OUT'" ;;
  round2) echo "Next: python3 '$HERE/score.py' '$OUT' --roads 4:10 6:15 8:25 12:5 --jobs 2" ;;
esac
