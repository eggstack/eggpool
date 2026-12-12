#!/usr/bin/env bash
# Render the operator's eleven client snippets with one binary and digest
# each one. The two runs use the same configuration and the same fresh
# database, so the digests are comparable.
#
#   operator_snippets.sh <binary> <label>
set -euo pipefail

BIN="$1"
LABEL="$2"
ROOT="$(cd "$(dirname "$0")" && pwd)"
WORK="$ROOT/operator-$LABEL"
rm -rf "$WORK"
mkdir -p "$WORK/home" "$WORK/out"

export HOME="$WORK/home"
export XDG_CONFIG_HOME="$HOME/.config"
export XDG_DATA_HOME="$HOME/.local/share"
export XDG_STATE_HOME="$HOME/.local/state"
export EGGPOOL_CONFIG="$WORK/config.toml"
export EGGPOOL_DEMO_PROVIDER_KEY="sk-dummy-not-a-real-key"
# Keep captured snippet fixtures non-secret; outputs use this placeholder.
export EGGPOOL_SERVER_API_KEY="EGGPOOL_SERVER_API_KEY"

cat > "$EGGPOOL_CONFIG" <<'TOML'
[deployment]
profile = "local"

[server]
host = "127.0.0.1"
port = 11981
api_key_env = "EGGPOOL_SERVER_API_KEY"
log_level = "INFO"

[database]
path = "DATABASE_PATH"

[providers.capture-upstream]
id = "capture-upstream"
base_url = "http://127.0.0.1:11982/v1"
protocols = ["openai"]

[[providers.capture-upstream.accounts]]
name = "capture-account"
api_key_env = "EGGPOOL_DEMO_PROVIDER_KEY"
weight = 1.0
redistribution_approved = true

[[providers.capture-upstream.static_models]]
id = "capture-model"
protocol = "openai"
TOML
python3 - "$EGGPOOL_CONFIG" "$WORK/usage.sqlite3" <<'PY'
import sys
config, database = sys.argv[1], sys.argv[2]
text = open(config, encoding="utf-8").read().replace("DATABASE_PATH", database)
open(config, "w", encoding="utf-8").write(text)
PY

TARGETS="opencode aider codex qwen-code kilo continue cline roo-code goose openhands"
for target in $TARGETS; do
  "$BIN" configsetup "$target" --no-clipboard --print-secret \
    > "$WORK/out/$target.snippet" 2> "$WORK/out/$target.stderr"
  if [ ! -s "$WORK/out/$target.snippet" ]; then
    echo "$target produced no snippet" >&2
    cat "$WORK/out/$target.stderr" >&2
    exit 1
  fi
done

# The Claude Code target has no output flags: it delivers to the clipboard.
"$BIN" configsetup claude-code > "$WORK/out/claude-code.stdout" 2> "$WORK/out/claude-code.stderr"
if command -v pbpaste >/dev/null 2>&1; then
  pbpaste > "$WORK/out/claude-code.snippet"
else
  echo "pbpaste is unavailable; the Claude Code snippet cannot be read back" >&2
  exit 1
fi
if [ ! -s "$WORK/out/claude-code.snippet" ]; then
  echo "the Claude Code clipboard delivery carried nothing" >&2
  cat "$WORK/out/claude-code.stderr" >&2
  exit 1
fi

# The opencode renderer writes a warning line onto stdout when the
# catalogue cannot be read, and that line carries a wall-clock timestamp.
# The timestamp is normalised out so the digest compares the rendered
# configuration rather than the moment it was rendered.
for target in claude-code $TARGETS; do
  digest="$(sed -E 's/^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}\.[0-9]+Z /<TIMESTAMP> /' \
    "$WORK/out/$target.snippet" | shasum -a 256 | cut -d' ' -f1)"
  echo "$target $digest"
done
