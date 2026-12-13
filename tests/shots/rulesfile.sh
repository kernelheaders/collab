# the rules file collab wrote at its start: a byte in it that is not UTF-8,
# then, once the screen said so, a file it can read again
. "$SHOTS/wait.sh"
shot_deadline 60
while ! rules=$(find "$COLLAB_HOME" -type f -name rules 2>/dev/null | head -n 1) || [ -z "$rules" ]; do shot_tick 'rules file' 0.2; done
printf 'Bash | sed -i | Use Edit.\nBash | \377 | x\n' > "$rules"
sleep 35
printf 'Bash | sed -i | Use Edit.\n' > "$rules"
