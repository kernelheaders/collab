# cem, not started, adds and claims a task with a long title while ann
# works (run with MEMBERS=ann,cem SHOTS_DELAY=1.5): its notice is cut to
# one line, and the scene opens it
sleep 9
STAY=40 sh "$SHOTS/mcp.sh" cem task '{"title":"1509: Re-run the Spend measurement in a debug build with the same input on main and on the branch, pinned to one performance core, and record allocations, bytes, CPU instructions and elapsed time per frame","claim":true}'
