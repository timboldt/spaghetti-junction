#!/bin/bash
# Run the bake-off, one model at a time. Start this from your own terminal.
#   ./bakeoff/run.sh --smoke      cheap check that every model starts and can build
#   ./bakeoff/run.sh              the real thing
# Settings (environment): MODELS, EFFORT, BUDGET, OUT, PLAN, BASE
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
SOURCE="$(git -C "$HERE" rev-parse --show-toplevel)"
MODELS="${MODELS:-claude-opus-5-6 claude-opus-5-5 claude-sonnet-5-6 claude-sonnet-5-5}"
EFFORT="${EFFORT:-high}"
BUDGET="${BUDGET:-25}"
BASE="${BASE:-b5e52d6}"
PLAN="${PLAN:-$HOME/.claude/plans/e50c404d-78d4-4fae-9289-27595dce39f0-drafts/plan-for-review.md}"
PROMPT="$(cat "$HERE/PROMPT.md")"
KIND=run

case "${1:-}" in
  "") ;;
  --smoke)
    KIND=smoke
    BUDGET=1
    PROMPT="This is a setup check. Run 'cargo init --lib --name smoke smoke', then in smoke/ run 'cargo add serde_json' and 'cargo build'. Commit the smoke folder. Reply OK if every command succeeded; otherwise quote the error. Do nothing else."
    ;;
  *) echo "usage: $0 [--smoke]" >&2; exit 64 ;;
esac

for tool in claude cargo git python3 rsvg-convert; do
  command -v "$tool" >/dev/null || { echo "missing: $tool" >&2; exit 1; }
done
[ -f "$PLAN" ] || { echo "plan not found: $PLAN (set PLAN=...)" >&2; exit 1; }

OUT="${OUT:-$HOME/workspace/spaghetti-bakeoff/$KIND-$(date +%Y%m%d-%H%M%S)}"
[ ! -e "$OUT" ] || { echo "already exists: $OUT" >&2; exit 1; }
BASE_SHA="$(git -C "$SOURCE" rev-parse "$BASE^{commit}")"
mkdir -p "$OUT"
# Freeze the inputs so a later edit to the plan can't reach only some of the models.
cp "$PLAN" "$OUT/PLAN.md"
printf '%s\n' "$PROMPT" > "$OUT/PROMPT.md"

# Shuffle, so no model always goes first.
ORDER="$(python3 -c 'import random,sys; m=sys.argv[1:]; random.shuffle(m); print(" ".join(m))' $MODELS)"
{
  echo "base=$BASE_SHA"; echo "order=$ORDER"; echo "effort=$EFFORT"; echo "budget_usd=$BUDGET"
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
  git -C "$repo" fetch -q "$SOURCE" "$BASE_SHA"
  git -C "$repo" checkout -q -b "bakeoff/${model#claude-}" FETCH_HEAD
  cp "$OUT/PLAN.md" "$repo/PLAN.md"
  printf '\ntarget/\n.cargo-home/\n' >> "$repo/.gitignore"
  git -C "$repo" add PLAN.md .gitignore
  git -C "$repo" commit -q -m "Bake-off starting point"
  git -C "$repo" rev-parse HEAD > "$dir/start-commit"

  echo "== $model started $(date '+%H:%M:%S')"
  start="$(date +%s)"
  status=0
  ( cd "$repo"
    CLAUDE_CODE_DISABLE_AUTO_MEMORY=1 CARGO_HOME="$repo/.cargo-home" \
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

if [ "$KIND" = run ]; then
  echo "Next: python3 '$HERE/score.py' '$OUT'"
fi
