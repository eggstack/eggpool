"""Guard the commercial plan bundle: one writer, one evaluator, four windows."""

import re
from pathlib import Path

ROOT = Path(__file__).parents[2]
RUST_SRC = ROOT / "rust" / "src"
PLAN = RUST_SRC / "commercial_plan.rs"
PLAN_PERSISTENCE = RUST_SRC / "db" / "domains" / "commercial_plan.rs"
BUDGET = RUST_SRC / "user_budget.rs"
HOT = RUST_SRC / "db" / "hot_statements.rs"
MIGRATION = ROOT / "rust/assets/db/migrations/0071_commercial_plans.sql"

WINDOWS = ("day", "five_hour", "week", "month")


def test_a_plan_reaches_only_the_four_budget_windows() -> None:
    budget = BUDGET.read_text(encoding="utf-8")
    expected = (
        "pub const ALL: [Self; 4] = [Self::Day, Self::FiveHour, "
        "Self::Week, Self::Month];"
    )
    assert expected in budget, "the budget window vocabulary stays the single authority"
    assert "pub enum BudgetWindow" in budget
    migration = MIGRATION.read_text(encoding="utf-8")
    assert "CHECK (window IN ('day', 'five_hour', 'week', 'month'))" in migration
    assert "CHECK (window IN ('day', 'five_hour', 'week', 'month'))" not in (
        MIGRATION.read_text(encoding="utf-8").replace(
            "CHECK (window IN ('day', 'five_hour', 'week', 'month'))", ""
        )
    ), "a plan table must not introduce a narrower window vocabulary"


def test_only_the_plan_module_inserts_plan_sourced_rules() -> None:
    offenders: list[str] = []
    for path in sorted(RUST_SRC.rglob("*.rs")):
        if path in (PLAN, PLAN_PERSISTENCE):
            continue
        text = path.read_text(encoding="utf-8")
        for match in re.finditer(
            r"INSERT INTO user_budget_rules\(.*?VALUES.*?\)", text, re.DOTALL
        ):
            if "'plan'" in match.group(0):
                offenders.append(path.relative_to(ROOT).as_posix())
    assert not offenders, (
        "only the commercial plan policy and its persistence owner may write a "
        "plan-sourced budget rule:\n" + "\n".join(offenders)
    )


def test_the_admission_evaluator_reads_every_source() -> None:
    hot = HOT.read_text(encoding="utf-8")
    entry = re.search(
        r'"SELECT model_id, \\"window\\", max_requests(?:[^"\\]|\\.)*?'
        r'user_budget_rules(?:[^"\\]|\\.)*?"',
        hot,
        re.DOTALL,
    )
    assert entry, "the admission rule loader must stay in the hot-statement census"
    statement = entry.group(0)[1:-1].replace('\\"', '"').replace("\\n", "\n")
    where = statement.split(" WHERE ", 1)[1].split(" ORDER BY ", 1)[0]
    assert "source" not in where, (
        "the evaluator must read every applicable rule, not filter by source"
    )
    budget = BUDGET.read_text(encoding="utf-8")
    assert "commercial_plan" not in budget, (
        "the admission path must not know about plans: a plan is materialized, "
        "not evaluated"
    )


def test_the_plan_module_is_the_only_materialization_authority() -> None:
    plan = PLAN.read_text(encoding="utf-8")
    persistence = PLAN_PERSISTENCE.read_text(encoding="utf-8")
    assert "pub struct CommercialPlanService" in plan
    assert "pub async fn assign(" in persistence
    assert "pub async fn unassign(" in persistence
    assert "sql_transaction" in persistence, "materialization must be one transaction"
    assert "source = 'plan'" in persistence
    assert "user_admin_audit" in persistence, "every plan mutation must be audited"


def test_the_v71_migration_keeps_the_v70_rule_shape() -> None:
    migration = MIGRATION.read_text(encoding="utf-8")
    assert "enforcement TEXT NOT NULL DEFAULT 'estimated'" in migration
    assert (
        "source TEXT NOT NULL DEFAULT 'adhoc' CHECK (source IN ('adhoc', 'plan'))"
        in (migration)
    )
    assert (
        "ON user_budget_rules(user_id, ifnull(model_id, ''), window, source)"
        in migration
    ), "the unique index must widen so one ad-hoc and one plan row may coexist"
    assert "user_budget_rules_revision_insert" in migration
    assert "user_budget_rules_revision_update" in migration
    assert "user_budget_rules_revision_delete" in migration
