set -o pipefail
cd /Users/davidbowman/projects/gorouter/.worktrees/feat-auto-20261114-af958a2f
echo "== fmt"
cargo fmt --manifest-path rust/Cargo.toml --all -- --check && echo "fmt ok"
echo "== clippy default"
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings 2>&1 | tail -3
echo "== clippy no-default"
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings 2>&1 | tail -3
echo "== check no-default"
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features 2>&1 | tail -3
echo "== test"
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1 > artifacts/m047-verify/cargo_test.log 2>&1
echo "cargo test exit=$?"
grep -c 'test result:' artifacts/m047-verify/cargo_test.log
echo "== matrix done"
