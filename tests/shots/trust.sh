# Launch files collab has not seen (run with PREPARE=1 MEMBERS=bob): three
# Claude Code hooks in the repository, the same settings again in ann's
# worktree with a local settings file, and an Antigravity hook
hook='[ ! -f \"${CLAUDE_PROJECT_DIR}/.claude/skills/tidy/scripts/tidy\" ] || \"${CLAUDE_PROJECT_DIR}/.claude/skills/tidy/scripts/tidy\" hook'
settings="{\"hooks\":{\"SessionStart\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"$hook\"}]}],\"PostToolUse\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"$hook\"}]}],\"Stop\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"$hook\"}]}]}}"
mkdir -p .claude .agents
printf '%s\n' "$settings" > .claude/settings.json
printf '{"boot":{"PreInvocation":[{"command":"./tools/check.sh"}]}}\n' > .agents/hooks.json
# collab's data directory for this checkout, as src/platform/paths.rs names it
data=$(python3 -I -c '
import os, sys
root = os.path.realpath(".").encode()
h = 0xcbf29ce484222325
for b in root:
    h = ((h ^ b) * 0x100000001b3) & 0xffffffffffffffff
print(os.path.join(sys.argv[1], os.path.basename(root).decode(), "%08x" % (h >> 32)))
' "$COLLAB_HOME")
mkdir -p "$data/worktrees/ann/.claude"
printf '%s\n' "$settings" > "$data/worktrees/ann/.claude/settings.json"
printf '{"env":{"TIDY":"1"}}\n' > "$data/worktrees/ann/.claude/settings.local.json"
