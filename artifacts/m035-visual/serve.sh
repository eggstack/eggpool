#!/bin/bash
# Serve the seeded M035 capture instance for live browser review.
set -u
OUT="/Users/davidbowman/projects/gorouter/.worktrees/feat-auto-20261114-af958a2f/artifacts/m035-visual"
BIN="/tmp/eggpool-w7/debug/eggpool"
export XDG_DATA_HOME="$OUT/home/.local/share"
export XDG_STATE_HOME="$OUT/home/.local/state"
export XDG_CONFIG_HOME="$OUT/home/.config"
export EGGPOOL_CONFIG="$OUT/config.toml"
cd "$OUT" || exit 1
exec "$BIN" serve
