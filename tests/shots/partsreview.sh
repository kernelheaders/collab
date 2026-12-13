# ann splits a task in three parts: one with a commit, one with none, one
# dropped; bob approves the first two with what he checked, then ann
# finishes the task and its done card lists each part (run with
# MEMBERS=ann,bob)
# collab up first: a read joins and leaves, holding nothing
sh "$SHOTS/mcp.sh" ann read '{}'
# ann's commit on her branch, in her worktree if collab made it, else in one
# of the script's own
wt=$(git worktree list --porcelain | sed -n 's/^worktree \(.*\/ann\)$/\1/p')
if [ -z "$wt" ]; then
  wt=$(mktemp -d)/ann
  git worktree add -q -B collab/ann "$wt"
fi
printf 'name: windows\n' > "$wt/ci.yml"
git -C "$wt" add ci.yml
git -C "$wt" -c user.name=ann -c user.email=ann@example.invalid -c commit.gpgsign=false commit -qm "Build on Windows"
# one session each: leaving reopens what it claimed, not what is in review;
# STAY gives the dones' git reads time before the session ends
STAY=8 sh "$SHOTS/mcp.sh" ann \
  task '{"title":"Windows support"}' \
  task '{"title":"CI on Windows","parent":1,"accept":["builds on windows-latest","the tests pass there"]}' \
  task '{"title":"Measure startup","parent":1,"accept":["a startup metric on the task"]}' \
  task '{"title":"MSI installer","parent":1,"accept":["an msi that installs collab","Start menu entry"]}' \
  claim '{"id":2}' done '{"id":2,"note":"ci.yml runs the tests on windows-latest"}' \
  claim '{"id":3}' done '{"id":3,"note":"1.8 s cold start, 3 runs","no_commit":true}' \
  drop '{"id":4,"note":"not needed: the zip release covers it"}'
STAY=8 sh "$SHOTS/mcp.sh" bob \
  review '{"id":2,"approve":true,"note":"good","checked":["ran the windows-latest job: 1403 tests pass","read ci.yml: no secrets"]}' \
  review '{"id":3,"approve":true,"note":"ok","checked":["the startup metric is on the task"]}'
STAY=90 sh "$SHOTS/mcp.sh" ann claim '{"id":1}' done '{"id":1,"note":"all parts in","no_commit":true}'
