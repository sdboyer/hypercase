#!/usr/bin/env bash
# Thresh's Claude Code Stop hook for this repository, which .claude/settings.json
# runs. At the end of a turn it taps the shoulder about seams (.thresh/thresh.yaml)
# the working tree touched. Its systemMessage reaches the human only;
# thresh-deliver.sh is what tells the agent. It notifies, and never gates.
#
# Thresh runs as the Go tool .thresh/go.mod names, so every clone runs the same
# thresh, with nothing to install but Go.
set -uo pipefail
ROOT=$(cd -P -- "${BASH_SOURCE[0]%/*}/../.." && pwd)

IFS=$'\x1f' read -r ACTIVE SESSION TRANSCRIPT < <(jq -r \
  '[.stop_hook_active // false, .session_id // "", .transcript_path // ""] | map(tostring) | join("\u001f")')

# Never participate in continuation loops.
[ "$ACTIVE" = "true" ] && exit 0

ERRFILE=$(mktemp)
trap 'rm -f "$ERRFILE"' EXIT
OUT=$(GOWORK=off go -C "$ROOT/.thresh" tool thresh check --repo "$ROOT" \
  --session "$SESSION" --transcript "$TRANSCRIPT" 2>"$ERRFILE")
RC=$?
ERR=$(<"$ERRFILE")

if [ "$RC" -ne 0 ]; then
  # Do not vanish on error (e.g. an invalid seam): surface it, and still never gate.
  jq -n --arg msg "⚠️ thresh could not run (signals suppressed):"$'\n'"$ERR" '{systemMessage: $msg}'
  exit 0
fi

# Surface only when there are actual signals, or a warning (e.g. the tap log
# couldn't be written); stay silent otherwise.
MSG=""
[[ "$OUT" == *"## Thresh"* ]] && MSG="$OUT"
[ -n "$ERR" ] && MSG="${MSG:+$MSG$'\n'}⚠️ $ERR"
[ -n "$MSG" ] && jq -n --arg msg "$MSG" '{systemMessage: $msg}'
exit 0
