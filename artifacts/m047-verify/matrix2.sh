set -o pipefail
cd /Users/davidbowman/projects/gorouter/.worktrees/feat-auto-20261114-af958a2f
OUT=artifacts/m047-verify
echo "== fmt"
cargo fmt --manifest-path rust/Cargo.toml --all -- --check && echo "fmt ok"
echo "== clippy default"
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings > $OUT/clippy_default.log 2>&1; echo "clippy default exit=$?"
echo "== clippy no-default"
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings > $OUT/clippy_nodefault.log 2>&1; echo "clippy no-default exit=$?"
echo "== check no-default"
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features > $OUT/check_nodefault.log 2>&1; echo "check no-default exit=$?"
echo "== test"
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1 > $OUT/cargo_test.log 2>&1; echo "cargo test exit=$?"
grep 'test result:' $OUT/cargo_test.log | awk '{p+=$4; f+=$6; i+=$8} END {print "passed="p" failed="f" ignored="i" binaries="NR}'
echo "== matrix done"
