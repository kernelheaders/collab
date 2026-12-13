#!/usr/bin/env bash
# Exercise the runner with a tiny real Cargo build and fake hardware counters.
set -euo pipefail
runner=$(realpath "$(dirname "$0")/bench-compare.sh")
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export TMPDIR="$tmp" PATH="$tmp/bin:$PATH"
mkdir "$tmp/bin" "$tmp/repo"
cat > "$tmp/bin/perf" <<'EOF'
#!/bin/sh
test "$1 $2 $3 $4 $5 $6 $8" = 'stat -x ; -e instructions:u -o --' || exit 1
out=$7
shift 8
if test "${FAIL:-}" = perf; then count='<not counted>'
else count=$((100 + COLLAB_BENCH_LOOPS * $(cat factor) * 11))
fi
printf '<not counted>;;cpu_atom/instructions/u;0;0.00;\n%s;;cpu_core/instructions/u;500;100.00;\n' "$count" > "$out"
exec "$@"
EOF
chmod +x "$tmp/bin/"*

cd "$tmp/repo"
git init -q -b main
git config user.name Test
git config user.email test@example.invalid
cat > Cargo.toml <<'EOF'
[package]
name = "bench-compare-fixture"
version = "0.1.0"
edition = "2024"
EOF
mkdir src
cat > src/lib.rs <<'EOF'
#[test]
#[ignore]
fn probe() {
    let factor = include_str!("../factor").trim().parse::<u64>().unwrap();
    let loops = std::env::var("COLLAB_BENCH_LOOPS").unwrap().parse::<u64>().unwrap();
    let n = factor * loops;
    println!("COLLAB_BENCH {n} {} {}", n * 5, n * 17);
    if std::env::var("FAIL").as_deref() == Ok("duplicate") {
        println!("COLLAB_BENCH 0 0 0");
    }
}
EOF
cargo generate-lockfile --offline
printf '2\n' > factor
git add Cargo.toml Cargo.lock src/lib.rs factor
GIT_AUTHOR_DATE=2020-01-01T12:00:00Z GIT_COMMITTER_DATE=2020-01-01T12:00:00Z git commit -qm before
base=$(git rev-parse HEAD)
git switch -qc change
printf '3\n' > factor
GIT_AUTHOR_DATE=2020-01-02T12:00:00Z GIT_COMMITTER_DATE=2020-01-02T12:00:00Z git commit -qam after
head=$(git rev-parse HEAD)
cpu=$(awk '/^Cpus_allowed_list:/ { split($2, cpus, /[-,]/); print cpus[1] }' /proc/self/status)
run() { bash "$runner" --cpu "$cpu" --loops 10 "$@"; }
run probe > "$tmp/table"
grep -Fx "Before: $base" "$tmp/table"
grep -Fx "After:  $head" "$tmp/table"
if ! awk '
    { gsub(/[][,]/, " ") }
    /^allocations/      { if ($2!=2  || $5!=3)  exit 1; found++ }
    /^bytes/            { if ($2!=10 || $5!=15) exit 1; found++ }
    /^CPU instructions/ { if ($3!=22 || $6!=33) exit 1; found++ }
    /^elapsed ns/       { if ($3!=34 || $6!=51) exit 1; found++ }
    END                 { if (found!=4) exit 1 }
' "$tmp/table"; then
    cat "$tmp/table" >&2
    exit 1
fi

# A patch made once applies identically to both archives, not to this checkout.
cat > "$tmp/probe.patch" <<'EOF'
diff --git a/fixture b/fixture
new file mode 100644
--- /dev/null
+++ b/fixture
@@ -0,0 +1 @@
+same input
EOF
run --patch "$tmp/probe.patch" probe > /dev/null
test ! -e fixture
test "$(cat "$tmp/collab-bench-$UID/src/fixture")" = 'same input'
test -z "$(git status --porcelain)"

expect_fail() {
    local reason=$1
    shift
    if run "$@" > "$tmp/failure" 2>&1; then
        printf 'expected failure: %s\n' "$reason" >&2
        exit 1
    fi
    grep -F -- "$reason" "$tmp/failure"
}
expect_fail 'ignored test not found' missing
FAIL=perf expect_fail 'no usable user CPU instruction count' probe
FAIL=duplicate expect_fail 'expected one COLLAB_BENCH line' probe
printf 'not a patch\n' > "$tmp/bad.patch"
expect_fail 'measurement patch does not apply' --patch "$tmp/bad.patch" probe
