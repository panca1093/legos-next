#!/bin/sh
# Trimmed port of the removed Go daemon's handlers/headless_test.go TestHeadlessApproval (session + message + stream slice) against a running daemon.
BASE=${BASE:-http://127.0.0.1:8000/api/v1}
pass=0; fail=0
check() { if [ "$2" = "$3" ]; then pass=$((pass+1)); echo "PASS $1"; else fail=$((fail+1)); echo "FAIL $1: got [$2] want [$3]"; fi; }
has() { case "$2" in *"$3"*) pass=$((pass+1)); echo "PASS $1";; *) fail=$((fail+1)); echo "FAIL $1: [$2] lacks [$3]";; esac; }
code() { curl -s -o /dev/null -w '%{http_code}' "$@"; }

SES=$(curl -s -X POST "$BASE/spaces/spc_fixture/sessions" -H 'content-type: application/json' -d '{}' | sed 's/.*"id":"\([^"]*\)".*/\1/')
has "create session" "$SES" ses_

curl -s -N -m 6 "$BASE/sessions/$SES/stream" > "${TMPDIR:-/tmp}/daemon-sse.txt" &
SSE=$!
sleep 0.5

check "missing idempotency key -> 400" "$(code -X POST "$BASE/sessions/$SES/messages" -H 'content-type: application/json' -d '{"text":"x"}')" 400
check "unknown session -> 404" "$(code -X POST "$BASE/sessions/nope/messages" -H 'Idempotency-Key: k' -H 'content-type: application/json' -d '{"text":"x"}')" 404
R1=$(curl -s -X POST "$BASE/sessions/$SES/messages" -H 'Idempotency-Key: turn-1' -H 'content-type: application/json' -d '{"text":"@Kai Show me the approval flow"}')
has "send -> message" "$R1" '"routed_to"'
R2=$(curl -s -X POST "$BASE/sessions/$SES/messages" -H 'Idempotency-Key: turn-1' -H 'content-type: application/json' -d '{"text":"@Kai Show me the approval flow"}')
check "idempotent retry same body" "$R2" "$R1"
check "same key, different text -> 409" "$(code -X POST "$BASE/sessions/$SES/messages" -H 'Idempotency-Key: turn-1' -H 'content-type: application/json' -d '{"text":"different"}')" 409

sleep 1.5
H=$(curl -s "$BASE/sessions/$SES/messages")
has "history durable: Ready. Approved." "$H" 'Ready. Approved.'

curl -s -o /dev/null -X POST "$BASE/sessions/$SES/messages" -H 'Idempotency-Key: turn-2' -H 'content-type: application/json' -d '{"text":"again"}'
sleep 1.5
has "turn 2 on reused engine" "$(curl -s "$BASE/sessions/$SES/messages")" 'Turn 2.'
check "one engine process (reuse)" "$(pgrep -f 'target/fakeengine' | wc -l | tr -d ' ')" 1

wait $SSE 2>/dev/null
SSEOUT=$(cat "${TMPDIR:-/tmp}/daemon-sse.txt")
has "sse: session.update chunk 1" "$SSEOUT" 'Ready. '
has "sse: session.update chunk 2" "$SSEOUT" 'Approved.'
has "sse: message.created" "$SSEOUT" 'message.created'

echo "passed=$pass failed=$fail"
[ "$fail" = 0 ]
