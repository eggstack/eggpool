set -o pipefail
cd /Users/davidbowman/projects/gorouter/.worktrees/feat-auto-20261114-af958a2f
OUT=artifacts/m047-verify
echo "== ruff format"
uv run ruff format --check scripts/ tests/tooling/ > $OUT/ruff_format.log 2>&1; echo "ruff format exit=$?"
echo "== ruff check"
uv run ruff check scripts/ tests/tooling/ > $OUT/ruff_check.log 2>&1; echo "ruff check exit=$?"
echo "== pyright"
uv run pyright scripts/ > $OUT/pyright.log 2>&1; echo "pyright exit=$?"
echo "== pytest"
uv run pytest tests/tooling/ -q --tb=short --maxfail=1 > $OUT/pytest.log 2>&1; echo "pytest exit=$?"
tail -4 $OUT/pytest.log
echo "== release docs"
uv run python scripts/validate_release_docs.py > $OUT/release_docs.log 2>&1; echo "release docs exit=$?"
tail -4 $OUT/release_docs.log
echo "== tooling done"
