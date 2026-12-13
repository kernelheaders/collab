# a post-merge hook that does not end, and a commit on ann's branch to merge
printf '#!/bin/sh\nexec sleep 60\n' > .git/hooks/post-merge
chmod +x .git/hooks/post-merge
. "$SHOTS/wait.sh"
shot_deadline 60
while ! wt=$(git worktree list --porcelain | sed -n 's/^worktree \(.*\/ann\)$/\1/p') || [ -z "$wt" ]; do shot_tick 'ann worktree' 0.2; done
printf 'fn lex() {}\n' > "$wt/lex.rs"
git -C "$wt" add lex.rs
git -C "$wt" -c user.name=ann -c user.email=ann@example.invalid commit -q -m 'Lexer (task 1): numbers'
