#!/bin/sh
# claude-sticky-notify installer for macOS / Linux (also works in Git Bash on Windows)
#
#   curl -fsSL https://raw.githubusercontent.com/librehyangSu/claude-sticky-notify/main/install.sh | sh
#   curl -fsSL https://raw.githubusercontent.com/librehyangSu/claude-sticky-notify/main/install.sh | sh -s -- --no-auto-dismiss
#
# Downloads the latest release binary and runs `claude-sticky-notify install`, which copies it to
# ~/.claude/bin and registers the Claude Code hooks in ~/.claude/settings.json (backup is kept).
set -eu

REPO="librehyangSu/claude-sticky-notify"

case "$(uname -s)" in
  Darwin) os=macos ;;
  Linux) os=linux ;;
  MINGW* | MSYS* | CYGWIN*) os=windows ;;
  *) echo "unsupported OS: $(uname -s)" >&2; exit 1 ;;
esac
case "$(uname -m)" in
  x86_64 | amd64) arch=x64 ;;
  arm64 | aarch64) arch=arm64 ;;
  *) echo "unsupported architecture: $(uname -m)" >&2; exit 1 ;;
esac
ext=""
[ "$os" = windows ] && ext=".exe"

# CLAUDE_STICKY_NOTIFY_VERSION=v0.1.0 pins a release (also works for pre-releases); default is the latest.
if [ -n "${CLAUDE_STICKY_NOTIFY_VERSION:-}" ]; then
  base="https://github.com/$REPO/releases/download/$CLAUDE_STICKY_NOTIFY_VERSION"
else
  base="https://github.com/$REPO/releases/latest/download"
fi
url="$base/claude-sticky-notify-$os-$arch$ext"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT INT TERM
bin="$tmp/claude-sticky-notify$ext"

echo "Downloading $url"
if command -v curl >/dev/null 2>&1; then
  curl -fsSL "$url" -o "$bin"
else
  wget -qO "$bin" "$url"
fi
chmod +x "$bin"
"$bin" install "$@"
