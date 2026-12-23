#!/usr/bin/env bash
# Thresh's agent-facing Claude Code hook for this repository, which
# .claude/settings.json runs after an edit (PostToolUse) and before each prompt
# (UserPromptSubmit). The Stop hook's systemMessage reaches only the human; this
# delivers taps to the agent as context, each with its ID, so the agent that
# crossed a seam hears about it and can later record whether it helped
# (`thresh verdict`). Each tap is delivered to a session once, and again only if
# its message changes. It notifies, and never gates.
#
# PostToolUse tells the agent mid-turn, while it can still change course;
# UserPromptSubmit catches what edits made through other tools (Bash) crossed.
# Thresh runs as the Go tool .thresh/go.mod names, as in run-thresh.sh.
set -uo pipefail
ROOT=$(cd -P -- "${BASH_SOURCE[0]%/*}/../.." && pwd)

IFS=$'\x1f' read -r EVENT SESSION TRANSCRIPT < <(jq -r \
  '[.hook_event_name // "", .session_id // "", .transcript_path // ""] | map(tostring) | join("\u001f")')

[ -n "$SESSION" ] || exit 0

# A failed run is surfaced by the Stop hook at the end of the turn; repeating
# it after every edit would only be noise.
OUT=$(GOWORK=off go -C "$ROOT/.thresh" tool thresh check --repo "$ROOT" \
  --session "$SESSION" --transcript "$TRANSCRIPT" --new 2>/dev/null) || exit 0

[ -n "$OUT" ] || exit 0
jq -n --arg ev "$EVENT" --arg ctx "$OUT" \
  '{hookSpecificOutput: {hookEventName: $ev, additionalContext: $ctx}}'
exit 0
