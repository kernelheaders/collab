# collab last ran here as an older release: its data says 0.0.1, written as
# soon as collab makes the data and before its screen reads it
. "$SHOTS/wait.sh"
shot_deadline 60
until dir=$(ls -d "$COLLAB_HOME"/repo/*/ 2>/dev/null); do shot_tick 'collab data' 0.01; done
echo 0.0.1 > "$dir/version"
