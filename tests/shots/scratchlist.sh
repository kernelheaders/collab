# Members' scratch (run with UI=terminal MEMBERS=ann,bob): ann holds task 1
# and has a build in it, bob dropped task 2 after a test run, and ann keeps
# a log outside her task directories; show.sh in the repo lists them
printf "COLLAB_HOME='%s' '%s' scratch\nsleep 5\n" "$COLLAB_HOME" "$COLLAB" > show.sh
# ann stays: her leaving would reopen task 1
STAY=90 sh "$SHOTS/mcp.sh" ann task '{"title":"Lexer: numbers","claim":true}' &
# bob's task after ann's, so the ids are 1 and 2
. "$SHOTS/wait.sh"
shot_deadline 60
while ! ann=$(find "$COLLAB_HOME" -path '*/ann/1' -type d | head -1) || [ -z "$ann" ]; do shot_tick 'ann scratch' 0.2; done
sh "$SHOTS/mcp.sh" bob task '{"title":"Parser: spans","claim":true}' drop '{"id":2,"note":"not needed: task 1 covers it"}'
bob=$(find "$COLLAB_HOME" -path '*/bob/2' -type d | head -1)
mkdir -p "$ann/target"
head -c 48000000 /dev/zero > "$ann/target/lexer"
head -c 3100000 /dev/zero > "$bob/test.log"
head -c 120000 /dev/zero > "$ann/../notes.log"
