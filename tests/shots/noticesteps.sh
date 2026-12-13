# cem, not started, adds, claims and finishes a task while ann and bob work
# (run with MEMBERS=ann,bob,cem SHOTS_DELAY=1.5): two quiet notices as work
# steps between their steps, and the done's loud line on its rail
sleep 10
STAY=40 sh "$SHOTS/mcp.sh" cem task '{"title":"1509: Re-run the Spend measurement and check the measuring rule","claim":true}' done '{"id":1,"note":"measured","no_commit":true}'
