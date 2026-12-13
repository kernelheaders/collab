# MEMBERS=ann,bob: ann adds task 1 with a part, task 2, and holds the part;
# she stays, as leaving gives it back. bob, in one session, asks until
# ann's plan waits for his review, then approves it: collab's notice to him
# goes to his scripted process, not to this session's read.
. "$SHOTS/wait.sh"
STAY=150 sh "$SHOTS/mcp.sh" ann task '{"title":"Parser"}' task '{"title":"Lexer: tokens and spans","parent":1}' claim '{"id":2}' &
init='{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"shot","version":"1"}}}'
# collab up first
shot_deadline 60
until printf '%s\n' "$init" | shot_timeout 5 "$COLLAB" mcp --as bob 2>&1 | grep -q '"id":1,"result"'; do
  shot_tick 'collab MCP' 1
done
# in the scene's directory, removed with it
found=$COLLAB_HOME/plan-found
call() { printf '{"jsonrpc":"2.0","id":%d,"method":"tools/call","params":{"name":"%s","arguments":%s}}\n' "$1" "$2" "$3"; }
# ann's 150 seconds bound the polls; the session ends 20 seconds after them
{
  printf '%s\n' "$init" '{"jsonrpc":"2.0","method":"notifications/initialized"}'
  n=2
  while [ $n -lt 77 ] && [ ! -s "$found" ]; do
    call $n query "{\"sql\":\"SELECT id AS planid FROM messages WHERE kind = 'plan' AND step = 'plan.review'\"}"
    n=$((n + 1))
    sleep 2
  done
  call $n read '{}'
  call $((n + 1)) review "{\"id\":$(cat "$found"),\"approve\":true,\"plan\":true,\"note\":\"It stays within task 2.\"}"
  sleep 5
} | shot_timeout 170 "$COLLAB" mcp --as bob 2>&1 | grep --line-buffered -o 'planid\\n[0-9]*' | while read -r line; do
  printf '%s' "${line##*n}" > "$found"
done
wait
