#!/bin/sh
# Run the printed commands against a fake release without using the network.
set -eu
installer=$(dirname "$0")/../install.sh
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir "$tmp/bin" "$tmp/release"
cat > "$tmp/release/collab" <<'EOF'
#!/bin/sh
test "$*" = doctor || exit 1
echo 'doctor ran'
EOF
chmod +x "$tmp/release/collab"
export archive="$tmp/release.tar.gz"
tar -czf "$archive" -C "$tmp/release" collab
digest=$( (sha256sum "$archive" 2>/dev/null || shasum -a 256 "$archive") | cut -d' ' -f1)
export digest
cat > "$tmp/bin/uname" <<'EOF'
#!/bin/sh
case $1 in -s) echo Linux ;; -m) echo x86_64 ;; *) exit 1 ;; esac
EOF
cat > "$tmp/bin/curl" <<'EOF'
#!/bin/sh
case "$*" in
  '-fsSL https://api.github.com/repos/stoolap/collab/releases/latest')
    printf '{"name":"collab-x86_64-unknown-linux-gnu.tar.gz","digest":"sha256:%s","browser_download_url":"fake-release"}\n' "$digest" ;;
  '-fsSL -o '*\ fake-release) cp "$archive" "$3" ;;
  *) exit 1 ;;
esac
EOF
chmod +x "$tmp/bin/uname" "$tmp/bin/curl"
export PATH="$tmp/bin:$PATH"

check_shell() (
  export SHELL="$1" HOME="$tmp/$3"
  mkdir "$HOME"
  output=$(sh "$installer")
  printf '%s\n' "$output" | grep -Fx "To keep this change, add that line to $2."
  path_command=$(printf '%s\n' "$output" | sed -n 's/^  \(export PATH=.*\)$/\1/p')
  full_command=$(printf '%s\n' "$output" | sed -n '/^Or run Collab by its full path:/{n;s/^  //;p;}')
  test "$("$SHELL" -c "$path_command
collab doctor")" = 'doctor ran'
  test "$("$SHELL" -c "$full_command doctor")" = 'doctor ran'
  test "$(ls -A "$HOME")" = .local
  test "$(PATH="$HOME/.local/bin:$PATH" sh "$installer")" = "collab installed: $HOME/.local/bin/collab"
)

for shell in bash zsh; do
  executable=$(command -v "$shell")
  check_shell "$executable" "~/.${shell}rc" "$shell"
  check_shell "$executable" "~/.${shell}rc" "$shell ' \$HOME \`false\` ! \\"
done
(
  unset SHELL
  export HOME="$tmp/unknown"
  output=$(sh "$installer")
  printf '%s\n' "$output" | grep -Fx "To keep this change, add that line to your shell's profile."
)
