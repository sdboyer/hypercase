#!/usr/bin/env bash
# Thresh's Claude Code Stop hook for this repository, which .claude/settings.json
# runs. At the end of a turn it taps the shoulder about seams (.thresh/thresh.yaml)
# the working tree touched. Its systemMessage reaches the human only;
# thresh-deliver.sh is what tells the agent. It notifies, and never gates.
#
# It checks the git checkout the session works in, which may be a worktree,
# and runs thresh as the Go tool that checkout's .thresh/go.mod names. So every
# clone runs the same thresh, with nothing to install but Go and jq. Leave
# thresh's global hooks out of your own settings here: they would run a second
# thresh, and show each tap twice.
set -uo pipefail
. "${BASH_SOURCE[0]%/*}/checkout.sh"

if ! command -v jq >/dev/null; then
  printf '%s\n' '{"systemMessage": "⚠️ thresh: the hooks in .thresh/hooks need jq, which is not on PATH."}'
  exit 0
fi
say() { jq -n --arg msg "$1" '{systemMessage: $msg}'; }

IFS=$'\x1f' read -r ACTIVE CWD SESSION TRANSCRIPT < <(jq -r \
  '[.stop_hook_active // false, .cwd // "", .session_id // "", .transcript_path // ""] | map(tostring) | join("\u001f")')

# Never participate in continuation loops.
[ "$ACTIVE" = "true" ] && exit 0

# A checkout without .thresh/ declares no seams.
TOP=$(checkout_top "$CWD")
[ -n "$TOP" ] && [ -d "$TOP/.thresh" ] || exit 0

ERRFILE=$(mktemp)
trap 'rm -f "$ERRFILE"' EXIT

# The go command's own output, such as a first build's downloads, shows only
# when the build fails.
if ! BIN=$(GOWORK=off go -C "$TOP/.thresh" tool -n thresh 2>"$ERRFILE"); then
  say "⚠️ thresh could not be built (signals suppressed):"$'\n'"$(<"$ERRFILE")"
  exit 0
fi

OUT=$("$BIN" check --repo "$TOP" --session "$SESSION" --transcript "$TRANSCRIPT" 2>"$ERRFILE")
RC=$?
ERR=$(<"$ERRFILE")

if [ "$RC" -ne 0 ]; then
  # Do not vanish on error (e.g. an invalid seam): surface it, and still never gate.
  say "⚠️ thresh could not run (signals suppressed):"$'\n'"$ERR"
  exit 0
fi

# Surface only when there are actual signals, or a warning (e.g. the tap log
# couldn't be written); stay silent otherwise.
MSG=""
[[ "$OUT" == *"## Thresh"* ]] && MSG="$OUT"
[ -n "$ERR" ] && MSG="${MSG:+$MSG$'\n'}⚠️ $ERR"
[ -n "$MSG" ] && say "$MSG"
exit 0
