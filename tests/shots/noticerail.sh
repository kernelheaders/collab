# cem adds, claims and finishes a task with a commit, bob approves it and
# collab merges it (run with MEMBERS=bob,cem SHOTS_DELAY=1.5): a task's way
# to the main branch, quiet and loud notices one after another
. "$SHOTS/wait.sh"
shot_deadline 60
while ! wt=$(git worktree list --porcelain | sed -n 's/^worktree \(.*\/cem\)$/\1/p') || [ -z "$wt" ]; do shot_tick 'cem worktree' 0.2; done
printf 'fn lex() {}\n' > "$wt/lex.rs"
git -C "$wt" add lex.rs
git -C "$wt" -c user.name=cem -c user.email=cem@example.invalid commit -q -m 'Lexer: numbers'
# cem stays: its leaving would reopen the task
STAY=90 sh "$SHOTS/mcp.sh" cem task '{"title":"Lexer: numbers end at the first letter","claim":true}' done '{"id":1,"note":"lex.rs: a number ends at the first letter"}'
