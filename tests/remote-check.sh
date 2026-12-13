#!/usr/bin/env bash
# Check a commit on Semih's Mac or Windows machine: cargo fmt, clippy and
# nextest in one temporary directory there, each stage with a time limit.
#
#   tests/remote-check.sh mac|win SHA [--limit SECONDS]
#
# --limit bounds clippy and nextest each (default 1500 s); fmt has 120 s.
# The first output line of the summary is "SHA · machine · stage · result ·
# duration · cleanup". The exit status is 0 when every stage passed, 1 when a
# stage failed, 2 when the check did not complete (a time limit, a busy
# machine, a copy error). A test still running at the nextest limit is
# "timed out", not "failed". The logs stay in $COLLAB_SCRATCH (else $TMPDIR)
# under remote-check-MACHINE-SHA.
#
# Limits: dependencies go vendored from the local cargo cache; no network,
# install, sudo or settings change on the remote machine; debug builds only.
# The remote directory is removed at the end, also after an error. A second
# run on the same machine stops at once with the reason.
set -euo pipefail

usage() {
    echo 'usage: tests/remote-check.sh mac|win SHA [--limit SECONDS]' >&2
    exit 2
}
[ $# -eq 2 ] || [ $# -eq 4 ] || usage
host=$1
case $host in mac | win) ;; *) usage ;; esac
limit=1500
if [ $# -eq 4 ]; then
    [ "$3" = --limit ] && [[ $4 =~ ^[1-9][0-9]*$ ]] || usage
    limit=$4
fi
here=$(cd "$(dirname "$0")" && pwd)
sha=$(git rev-parse --verify "$2^{commit}")
short=${sha:0:8}
out=${COLLAB_SCRATCH:-${TMPDIR:-/tmp}}/remote-check-$host-$short
rm -rf -- "$out"
mkdir -p "$out"
stage_dir=$(mktemp -d)
remote=''
cleaned='none'
ssh_opts=(-T -o LogLevel=ERROR -o BatchMode=yes -o ConnectTimeout=8 -o ServerAliveInterval=30 -o ServerAliveCountMax=4)

# on_host SCRIPT: run SCRIPT on the machine. A Unix script goes on stdin, so
# no remote command line names the directory (cleanup looks for it there).
on_host() {
    if [ "$host" = win ]; then
        ssh "${ssh_opts[@]}" win "powershell.exe -NoProfile -NonInteractive -EncodedCommand $(
            printf '$ProgressPreference = "SilentlyContinue"\n%s' "$1" | iconv -f UTF-8 -t UTF-16LE | base64 | tr -d '\n')"
    else
        printf '%s\n' "$1" | ssh "${ssh_opts[@]}" "$host" 'bash -s'
    fi
}

# Stop what still runs from the remote directory (by exact pid), remove it,
# then check that neither the directory nor such a process is left.
remove_remote() {
    [ -n "$remote" ] || return 0
    local r
    if [ "$host" = win ]; then
        r=$(on_host "\$ErrorActionPreference = 'Stop'
\$dir = '$remote'
\$pidFile = Join-Path \$dir 'runner.pid'
\$ids = @()
if (Test-Path -LiteralPath \$pidFile) { \$ids += [int](Get-Content -LiteralPath \$pidFile) }
\$mine = { param(\$p) (\$p.CommandLine -and \$p.CommandLine.Contains(\$dir)) -or (\$p.ExecutablePath -and \$p.ExecutablePath.StartsWith(\$dir)) }
\$ids += Get-CimInstance Win32_Process | Where-Object { & \$mine \$_ } | ForEach-Object { \$_.ProcessId }
foreach (\$id in \$ids) { Stop-Process -Id \$id -Force -ErrorAction SilentlyContinue }
Start-Sleep -Seconds 1
Remove-Item -LiteralPath \$dir -Recurse -Force -ErrorAction SilentlyContinue
\$left = @(Get-CimInstance Win32_Process | Where-Object { & \$mine \$_ })
if (Test-Path -LiteralPath \$dir) { 'left: directory ' + \$dir }
elseif (\$left.Count) { 'left: ' + \$left.Count + ' processes' }
else { 'removed' }" | tr -d '\r') || r='left: unknown, ssh failed'
    else
        r=$(on_host "dir=$(printf '%q' "$remote")
mine() { ps -axo pid=,command= | while read -r p c; do
    [ \"\$p\" != \$\$ ] && case \$c in *\"\$dir\"*) echo \"\$p\" ;; esac; done; }
ids=\$(cat \"\$dir/runner.pid\" 2>/dev/null; mine)
[ -z \"\$ids\" ] || kill -KILL \$ids 2>/dev/null
sleep 1
rm -rf -- \"\$dir\"
left=\$(mine | wc -l | tr -d ' ')
if [ -e \"\$dir\" ]; then echo \"left: directory \$dir\"
elif [ \"\$left\" != 0 ]; then echo \"left: \$left processes\"
else echo removed; fi") || r='left: unknown, ssh failed'
    fi
    cleaned=${r##*$'\n'}
    remote=''
}

finish_early() {
    local rc=$?
    remove_remote
    rm -rf -- "$stage_dir"
    exit "$rc"
}
trap finish_early EXIT
trap 'exit 130' INT TERM

# report STAGE RESULT: write the summary and leave with its exit status.
report() {
    local status=2
    case $2 in passed) status=0 ;; failed) status=1 ;; esac
    remove_remote
    {
        echo "$short · $host · $1 · $2 · ${SECONDS}s · $cleaned"
        cat "$out/details" 2>/dev/null || true
        echo "log: $out"
    } | tee "$out/summary"
    rm -rf -- "$stage_dir"
    trap - EXIT
    exit "$status"
}

# Bundle the commit with vendored dependencies.
mkdir "$stage_dir/src"
git archive "$sha" | tar -xf - -C "$stage_dir/src"
if ! (cd "$stage_dir/src" && CARGO_NET_OFFLINE=true cargo vendor --locked -q "$stage_dir/vendor" >/dev/null) \
    2>"$out/bundle.log"; then
    echo "bundle: cargo vendor failed, see $out/bundle.log" >"$out/details"
    report bundle incomplete
fi
mkdir -p "$stage_dir/vendor"
cp "$here/remote-check-run.sh" "$stage_dir/run.sh"
cp "$here/remote-check-run.ps1" "$stage_dir/run.ps1"

# Take the machine: stop when a cargo runs there or another check holds it.
if [ "$host" = win ]; then
    lock=$(on_host "\$ErrorActionPreference = 'Stop'
\$busy = @(Get-Process cargo, rustc, cargo-nextest, clippy-driver -ErrorAction SilentlyContinue)
if (\$busy.Count) { 'busy: cargo runs there (pid ' + ((\$busy | ForEach-Object { \$_.Id }) -join ' ') + ')'; exit }
\$dir = Join-Path ([IO.Path]::GetTempPath()) 'collab-check'
if (Test-Path -LiteralPath \$dir) { 'busy: ' + \$dir + ' exists since ' + (Get-Item -LiteralPath \$dir).CreationTime.ToString('s') + '; another check runs, or a killed one left it'; exit }
New-Item -Type Directory -Path \$dir | Out-Null
'dir: ' + \$dir" | tr -d '\r') || lock='busy: ssh failed'
else
    lock=$(on_host 'busy=$(pgrep -x "cargo|rustc|cargo-nextest|clippy-driver" | tr "\n" " ")
if [ -n "$busy" ]; then echo "busy: cargo runs there (pid ${busy% })"; exit; fi
dir=${TMPDIR:-/tmp}; dir=${dir%/}/collab-check
if ! mkdir "$dir" 2>/dev/null; then
    echo "busy: $dir exists since $(ls -ld "$dir" | awk "{print \$6, \$7, \$8}"); another check runs, or a killed one left it"; exit
fi
echo "dir: $dir"') || lock='busy: ssh failed'
fi
lock=${lock##*$'\n'}
case $lock in
'dir: '*) remote=${lock#dir: } ;;
*)
    echo "$lock" >"$out/details"
    report start incomplete
    ;;
esac
echo "$short on $host in $remote"

if ! tar -czf - -C "$stage_dir" src vendor run.sh run.ps1 | ssh "${ssh_opts[@]}" "$host" "tar -xzf - -C \"$remote\""; then
    echo 'copy: the bundle did not reach the machine' >"$out/details"
    report copy incomplete
fi

if [ "$host" = win ]; then
    # The execution policy may refuse a script file: run its text instead.
    on_host "& ([scriptblock]::Create([IO.File]::ReadAllText('$remote\\run.ps1'))) -Dir '$remote' -FmtLimit 120 -BuildLimit $limit" | tr -d '\r' | tee "$out/run.log" || true
else
    on_host "dir=$(printf '%q' "$remote") fmt_limit=120 build_limit=$limit
$(cat "$stage_dir/run.sh")" | tee "$out/run.log" || true
fi
ssh "${ssh_opts[@]}" "$host" "tar -cf - -C \"$remote\" logs" | tar -xf - -C "$out" 2>/dev/null || true

# test_names LOG DEADLINE: "failed NAME" and "timed out NAME" lines from the
# nextest log, then "no result N" for tests the limit stopped unnamed. Lines
# after the deadline mark come from the stop itself: those tests timed out.
test_names() {
    awk -v deadline="$2" '
        /^ *Summary \[/ { exit }
        /^collab-check: deadline$/ { late = 1; next }
        /^ *Starting [0-9]+ tests? / { total += $2; next }
        match($0, /^ *[A-Z][A-Z0-9 -]* \[[^]]*\] /) {
            status = substr($0, 1, RLENGTH)
            name = substr($0, RLENGTH + 1)
            sub(/^ */, "", status)
            sub(/ \[.*$/, "", status)
            sub(/^\([^)]*\) /, "", name)
            if (status == "SLOW" || status == "TERMINATING" || status ~ /^TRY /) {
                if (!(name in ended)) running[name] = 1
                next
            }
            if (name in ended) next
            ended[name] = 1
            count++
            delete running[name]
            if (late || status == "TIMEOUT") print "timed out " name
            else if (status == "FAIL" || status == "ABORT" || status == "LEAK-FAIL" || status ~ /^SIG/) print "failed " name
        }
        END {
            if (deadline != 1) exit
            for (name in running) { print "timed out " name; count++ }
            if (total > count) print "no result " total - count
        }' "$1" | sort
}

# Read each stage's result; the first that did not pass names the summary.
first=''
worst=passed
: >"$out/details"
for name in fmt clippy test; do
    line=$(grep "^$name " "$out/logs/stages" 2>/dev/null || true)
    if [ -z "$line" ]; then
        echo "$name: no result, see $out/run.log" >>"$out/details"
        result=incomplete
    else
        read -r _ rc secs hit <<<"$line"
        if [ "$name" = test ] && [ "$rc" != 0 ]; then
            test_names "$out/logs/test.log" "$hit" >"$out/tests"
            if grep -q '^failed ' "$out/tests"; then result=failed
            elif [ "$hit" = 1 ] || grep -q '^timed out ' "$out/tests"; then result='timed out'
            else result=failed
            fi
        elif [ "$hit" = 1 ]; then result='timed out'
        elif [ "$rc" = 0 ]; then result=passed
        else result=failed
        fi
        echo "$name: $result in ${secs}s" >>"$out/details"
        if [ "$name" = test ] && [ -s "$out/tests" ]; then
            sed -e 's/^no result \(.*\)/  no result: \1 more tests/' -e 's/^timed out /  timed out: /' \
                -e 's/^failed /  failed: /' "$out/tests" >>"$out/details"
        elif [ "$result" = failed ]; then
            grep -m 10 -E '^(error|Diff in|warning)' "$out/logs/$name.log" | sed 's/^/  /' >>"$out/details" || true
        fi
    fi
    if [ "$result" = failed ] && [ "$worst" != failed ]; then
        worst=failed
        first=$name
    elif [ "$result" != passed ] && [ "$worst" = passed ]; then
        worst=$result
        first=$name
    fi
done
report "${first:-test}" "$worst"
