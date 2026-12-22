//! The logical schema authority and its live database validators.
//!
//! The manifest is a backend-neutral description of the shared v89 logical
//! schema plus backend-scoped PostgreSQL coordination tables. SQLite compares
//! only shared tables; PostgreSQL compares shared and PostgreSQL-scoped tables.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio_rusqlite::rusqlite::{Connection, Error as SqliteError};

use super::{Database, DatabaseError, MigrationRunner};

const MANIFEST_JSON: &str = include_str!("../../assets/db/schema_manifest.json");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogicalType {
    Integer,
    Real,
    Text,
    Blob,
    Boolean,
    Timestamp,
    Json,
}

/// A table's backend scope. Shared tables participate in every backend;
/// backend-specific declarations are reserved for later PostgreSQL or SQLite
/// coordination tables.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackendScope {
    Shared,
    Sqlite,
    PostgreSql,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SchemaManifest {
    pub schema_version: i64,
    pub tables: Vec<TableManifest>,
    pub triggers: Vec<TriggerManifest>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableManifest {
    pub name: String,
    pub scope: BackendScope,
    pub columns: Vec<ColumnManifest>,
    pub primary_key: Vec<String>,
    pub unique_constraints: Vec<UniqueConstraintManifest>,
    pub indexes: Vec<IndexManifest>,
    pub checks: Vec<CheckManifest>,
    pub foreign_keys: Vec<ForeignKeyManifest>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColumnManifest {
    pub name: String,
    pub logical_type: LogicalType,
    pub nullable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UniqueConstraintManifest {
    pub columns: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexManifest {
    pub name: String,
    pub columns: Vec<String>,
    pub unique: bool,
    pub predicate: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckManifest {
    pub column: Option<String>,
    pub expression: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForeignKeyManifest {
    pub columns: Vec<String>,
    pub referenced_table: String,
    pub referenced_columns: Vec<String>,
    pub on_update: String,
    pub on_delete: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TriggerManifest {
    pub name: String,
    pub table: String,
    pub scope: BackendScope,
    pub mechanism: String,
    pub timing: String,
    pub event: String,
    pub update_columns: Vec<String>,
    pub condition: Option<String>,
    pub effects: Vec<TriggerEffect>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TriggerEffect {
    Update {
        table: String,
        assignments: Vec<TriggerAssignment>,
        predicate: String,
    },
    InsertIfAbsent {
        table: String,
        columns: Vec<String>,
        values: Vec<String>,
        guard: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TriggerAssignment {
    Increment { column: String, delta: i64 },
    AddField { column: String, source: String },
    SetTimestamp { column: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SchemaManifestReport {
    pub schema_version: i64,
    pub tables: usize,
    pub columns: usize,
    pub unique_constraints: usize,
    pub indexes: usize,
    pub checks: usize,
    pub foreign_keys: usize,
    pub triggers: usize,
}

#[derive(Debug, Error)]
pub enum SchemaManifestError {
    #[error("invalid embedded schema manifest: {0}")]
    Invalid(String),
    #[error("schema manifest drift: {0}")]
    Drift(String),
    #[error("schema manifest migration authority mismatch: {0}")]
    Migration(String),
    #[error("schema introspection failed: {0}")]
    Introspection(String),
    #[error(transparent)]
    Database(#[from] DatabaseError),
}

impl SchemaManifest {
    pub fn embedded() -> Result<Self, SchemaManifestError> {
        serde_json::from_str(MANIFEST_JSON)
            .map_err(|error| SchemaManifestError::Invalid(error.to_string()))
    }

    pub async fn validate_against_database(
        &self,
        database: &Database,
    ) -> Result<SchemaManifestReport, SchemaManifestError> {
        let expected_head = migrations_head()?;
        if self.schema_version != expected_head {
            return Err(SchemaManifestError::Migration(format!(
                "manifest schema version {} does not match migration head {expected_head}",
                self.schema_version
            )));
        }
        match database.backend() {
            crate::db::contract::BackendKind::Sqlite => {
                let raw = introspect_raw(database).await?;
                let live = manifest_from_raw(&raw, raw.applied_schema_version)?;
                if live.schema_version != raw.applied_schema_version {
                    return Err(SchemaManifestError::Migration(format!(
                        "live schema head {} does not match manifest head {}",
                        raw.applied_schema_version, live.schema_version
                    )));
                }
                let drift = collect_drift(self, &live);
                if !drift.is_empty() {
                    return Err(SchemaManifestError::Drift(drift.join("; ")));
                }
                Ok(report(&live))
            }
            crate::db::contract::BackendKind::PostgreSql => {
                #[cfg(feature = "postgres")]
                {
                    postgres::validate(self, database).await
                }
                #[cfg(not(feature = "postgres"))]
                {
                    Err(SchemaManifestError::Database(
                        DatabaseError::UnsupportedCapability {
                            capability: "postgres feature",
                        },
                    ))
                }
            }
        }
    }
}

/// Validate the committed manifest, migration checksums, and the live v89
/// SQLite schema against each other.
pub async fn validate_live_schema(
    database: &Database,
) -> Result<SchemaManifestReport, SchemaManifestError> {
    match database.backend() {
        crate::db::contract::BackendKind::Sqlite => {
            MigrationRunner::validate_embedded_checksums()
                .map_err(|error| SchemaManifestError::Migration(error.to_string()))?;
        }
        crate::db::contract::BackendKind::PostgreSql => {
            MigrationRunner::validate_embedded_postgres_checksums()
                .map_err(|error| SchemaManifestError::Migration(error.to_string()))?;
        }
    }
    let manifest = SchemaManifest::embedded()?;
    manifest.validate_against_database(database).await
}

fn migrations_head() -> Result<i64, SchemaManifestError> {
    let migrations = MigrationRunner::migrations();
    let head = migrations
        .last()
        .map(|migration| i64::from(migration.version))
        .unwrap_or(0);
    if migrations.len() != 89 || head != 89 {
        return Err(SchemaManifestError::Migration(format!(
            "expected 89 migrations with head 89, found {} with head {head}",
            migrations.len()
        )));
    }
    Ok(head)
}

fn report(manifest: &SchemaManifest) -> SchemaManifestReport {
    SchemaManifestReport {
        schema_version: manifest.schema_version,
        tables: manifest.tables.len(),
        columns: manifest
            .tables
            .iter()
            .map(|table| table.columns.len())
            .sum(),
        unique_constraints: manifest
            .tables
            .iter()
            .map(|table| table.unique_constraints.len())
            .sum(),
        indexes: manifest
            .tables
            .iter()
            .map(|table| table.indexes.len())
            .sum(),
        checks: manifest.tables.iter().map(|table| table.checks.len()).sum(),
        foreign_keys: manifest
            .tables
            .iter()
            .map(|table| table.foreign_keys.len())
            .sum(),
        triggers: manifest.triggers.len(),
    }
}

fn collect_drift(manifest: &SchemaManifest, live: &SchemaManifest) -> Vec<String> {
    collect_drift_for_backend(manifest, live, crate::db::contract::BackendKind::Sqlite)
}

fn collect_drift_for_backend(
    manifest: &SchemaManifest,
    live: &SchemaManifest,
    backend: crate::db::contract::BackendKind,
) -> Vec<String> {
    let mut drift = Vec::new();
    if manifest.schema_version != live.schema_version {
        drift.push(format!(
            "schema version {} != live {}",
            manifest.schema_version, live.schema_version
        ));
    }

    let expected_tables: BTreeMap<&str, &TableManifest> = manifest
        .tables
        .iter()
        .filter(|table| match backend {
            crate::db::contract::BackendKind::Sqlite => table.scope != BackendScope::PostgreSql,
            crate::db::contract::BackendKind::PostgreSql => table.scope != BackendScope::Sqlite,
        })
        .map(|table| (table.name.as_str(), table))
        .collect();
    let live_tables: BTreeMap<&str, &TableManifest> = live
        .tables
        .iter()
        .map(|table| (table.name.as_str(), table))
        .collect();
    for name in expected_tables.keys() {
        if !live_tables.contains_key(name) {
            drift.push(format!("missing table {name}"));
        }
    }
    for name in live_tables.keys() {
        if !expected_tables.contains_key(name) {
            drift.push(format!("unexpected table {name}"));
        }
    }
    for (name, expected) in &expected_tables {
        if let Some(actual) = live_tables.get(name) {
            compare_table(name, expected, actual, &mut drift);
        }
    }

    let expected_triggers: BTreeMap<&str, &TriggerManifest> = manifest
        .triggers
        .iter()
        .filter(|trigger| match backend {
            crate::db::contract::BackendKind::Sqlite => trigger.scope != BackendScope::PostgreSql,
            crate::db::contract::BackendKind::PostgreSql => trigger.scope != BackendScope::Sqlite,
        })
        .map(|trigger| (trigger.name.as_str(), trigger))
        .collect();
    let live_triggers: BTreeMap<&str, &TriggerManifest> = live
        .triggers
        .iter()
        .map(|trigger| (trigger.name.as_str(), trigger))
        .collect();
    for name in expected_triggers.keys() {
        if !live_triggers.contains_key(name) {
            drift.push(format!("missing trigger {name}"));
        }
    }
    for name in live_triggers.keys() {
        if !expected_triggers.contains_key(name) {
            drift.push(format!("unexpected trigger {name}"));
        }
    }
    for (name, expected) in &expected_triggers {
        if let Some(actual) = live_triggers.get(name)
            && expected != actual
        {
            drift.push(format!(
                "trigger {name} effect mismatch: expected {expected:?}, got {actual:?}"
            ));
        }
    }
    drift
}

fn compare_table(
    table: &str,
    expected: &TableManifest,
    actual: &TableManifest,
    drift: &mut Vec<String>,
) {
    let expected_columns: BTreeMap<&str, &ColumnManifest> = expected
        .columns
        .iter()
        .map(|column| (column.name.as_str(), column))
        .collect();
    let actual_columns: BTreeMap<&str, &ColumnManifest> = actual
        .columns
        .iter()
        .map(|column| (column.name.as_str(), column))
        .collect();
    for name in expected_columns.keys() {
        if !actual_columns.contains_key(name) {
            drift.push(format!("table {table} is missing column {name}"));
        }
    }
    for name in actual_columns.keys() {
        if !expected_columns.contains_key(name) {
            drift.push(format!("table {table} has unexpected column {name}"));
        }
    }
    for (name, expected_column) in &expected_columns {
        if let Some(actual_column) = actual_columns.get(name) {
            if expected_column.logical_type != actual_column.logical_type {
                drift.push(format!(
                    "column {table}.{name} logical type is {:?}, expected {:?}",
                    actual_column.logical_type, expected_column.logical_type
                ));
            }
            if expected_column.nullable != actual_column.nullable {
                drift.push(format!(
                    "column {table}.{name} nullability is {}, expected {}",
                    actual_column.nullable, expected_column.nullable
                ));
            }
        }
    }
    if expected.primary_key != actual.primary_key {
        drift.push(format!(
            "table {table} primary key is {:?}, expected {:?}",
            actual.primary_key, expected.primary_key
        ));
    }
    if expected.unique_constraints != actual.unique_constraints {
        drift.push(format!(
            "table {table} unique constraints differ: expected {:?}, got {:?}",
            expected.unique_constraints, actual.unique_constraints
        ));
    }
    let expected_indexes: BTreeMap<&str, &IndexManifest> = expected
        .indexes
        .iter()
        .map(|index| (index.name.as_str(), index))
        .collect();
    let actual_indexes: BTreeMap<&str, &IndexManifest> = actual
        .indexes
        .iter()
        .map(|index| (index.name.as_str(), index))
        .collect();
    for name in expected_indexes.keys() {
        if !actual_indexes.contains_key(name) {
            drift.push(format!("table {table} is missing index {name}"));
        }
    }
    for name in actual_indexes.keys() {
        if !expected_indexes.contains_key(name) {
            drift.push(format!("table {table} has unexpected index {name}"));
        }
    }
    for (name, expected_index) in &expected_indexes {
        if let Some(actual_index) = actual_indexes.get(name)
            && expected_index != actual_index
        {
            drift.push(format!(
                "table {table} index {name} differs: expected {expected_index:?}, got {actual_index:?}"
            ));
        }
    }
    if expected.checks != actual.checks {
        drift.push(format!(
            "table {table} check constraints differ: expected {:?}, got {:?}",
            expected.checks, actual.checks
        ));
    }
    if expected.foreign_keys != actual.foreign_keys {
        drift.push(format!(
            "table {table} foreign keys differ: expected {:?}, got {:?}",
            expected.foreign_keys, actual.foreign_keys
        ));
    }
}

#[derive(Debug, Clone)]
struct RawSchema {
    applied_schema_version: i64,
    tables: Vec<RawSqlObject>,
    triggers: Vec<RawSqlObject>,
    indexes: Vec<RawSqlObject>,
    columns: BTreeMap<String, Vec<RawColumn>>,
    index_lists: BTreeMap<String, Vec<RawIndexList>>,
    index_infos: BTreeMap<String, Vec<RawIndexInfo>>,
    foreign_keys: BTreeMap<String, Vec<RawForeignKey>>,
}

#[derive(Debug, Clone)]
struct RawSqlObject {
    name: String,
    table: String,
    sql: String,
}

#[derive(Debug, Clone)]
struct RawColumn {
    name: String,
    declared_type: String,
    not_null: bool,
    primary_key: i64,
}

#[derive(Debug, Clone)]
struct RawIndexList {
    name: String,
    unique: bool,
    origin: String,
}

#[derive(Debug, Clone)]
struct RawIndexInfo {
    name: Option<String>,
}

#[derive(Debug, Clone)]
struct RawForeignKey {
    id: i64,
    seq: i64,
    referenced_table: String,
    from: String,
    to: Option<String>,
    on_update: String,
    on_delete: String,
}

async fn introspect_raw(database: &Database) -> Result<RawSchema, SchemaManifestError> {
    database
        .call(|connection| {
            let applied_schema_version = connection.query_row(
                "SELECT COALESCE(MAX(version), 0) FROM _migrations",
                [],
                |row| row.get::<_, i64>(0),
            )?;
            let tables = query_sql_objects(
                connection,
                "SELECT name, name, COALESCE(sql, '') FROM sqlite_master \
                 WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
            )?;
            let triggers = query_sql_objects(
                connection,
                "SELECT name, tbl_name, COALESCE(sql, '') FROM sqlite_master \
                 WHERE type = 'trigger' ORDER BY name",
            )?;
            let indexes = query_sql_objects(
                connection,
                "SELECT name, tbl_name, sql FROM sqlite_master \
                 WHERE type = 'index' AND sql IS NOT NULL ORDER BY name",
            )?;

            let mut columns = BTreeMap::new();
            let mut index_lists = BTreeMap::new();
            let mut index_infos = BTreeMap::new();
            let mut foreign_keys = BTreeMap::new();
            for table in &tables {
                let mut statement = connection.prepare(
                    "SELECT name, type, \"notnull\", pk FROM pragma_table_info(?1) ORDER BY cid",
                )?;
                let table_columns = statement
                    .query_map([table.name.as_str()], |row| {
                        Ok(RawColumn {
                            name: row.get(0)?,
                            declared_type: row.get(1)?,
                            not_null: row.get::<_, i64>(2)? != 0,
                            primary_key: row.get(3)?,
                        })
                    })?
                    .collect::<Result<Vec<_>, _>>()?;
                columns.insert(table.name.clone(), table_columns);

                let mut statement = connection.prepare(
                    "SELECT name, \"unique\", origin FROM pragma_index_list(?1) ORDER BY seq",
                )?;
                let table_indexes = statement
                    .query_map([table.name.as_str()], |row| {
                        Ok(RawIndexList {
                            name: row.get(0)?,
                            unique: row.get::<_, i64>(1)? != 0,
                            origin: row.get(2)?,
                        })
                    })?
                    .collect::<Result<Vec<_>, _>>()?;
                for index in &table_indexes {
                    let mut statement = connection
                        .prepare("SELECT name FROM pragma_index_info(?1) ORDER BY seqno")?;
                    let infos = statement
                        .query_map([index.name.as_str()], |row| {
                            Ok(RawIndexInfo { name: row.get(0)? })
                        })?
                        .collect::<Result<Vec<_>, _>>()?;
                    index_infos.insert(index.name.clone(), infos);
                }
                index_lists.insert(table.name.clone(), table_indexes);

                let mut statement = connection.prepare(
                    "SELECT id, seq, \"table\", \"from\", \"to\", on_update, on_delete \
                     FROM pragma_foreign_key_list(?1) ORDER BY id, seq",
                )?;
                let keys = statement
                    .query_map([table.name.as_str()], |row| {
                        Ok(RawForeignKey {
                            id: row.get(0)?,
                            seq: row.get(1)?,
                            referenced_table: row.get(2)?,
                            from: row.get(3)?,
                            to: row.get(4)?,
                            on_update: row.get(5)?,
                            on_delete: row.get(6)?,
                        })
                    })?
                    .collect::<Result<Vec<_>, _>>()?;
                foreign_keys.insert(table.name.clone(), keys);
            }

            Ok(RawSchema {
                applied_schema_version,
                tables,
                triggers,
                indexes,
                columns,
                index_lists,
                index_infos,
                foreign_keys,
            })
        })
        .await
        .map_err(SchemaManifestError::Database)
}

fn query_sql_objects(connection: &Connection, sql: &str) -> Result<Vec<RawSqlObject>, SqliteError> {
    let mut statement = connection.prepare(sql)?;
    statement
        .query_map([], |row| {
            Ok(RawSqlObject {
                name: row.get(0)?,
                table: row.get(1)?,
                sql: row.get(2)?,
            })
        })?
        .collect()
}

fn manifest_from_raw(
    raw: &RawSchema,
    schema_version: i64,
) -> Result<SchemaManifest, SchemaManifestError> {
    let mut tables = Vec::new();
    for table in &raw.tables {
        let checks = parse_table_checks(&table.sql).map_err(|error| {
            SchemaManifestError::Introspection(format!("table {}: {error}", table.name))
        })?;
        let mut columns = raw
            .columns
            .get(&table.name)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .map(|column| {
                let logical_type = logical_type(&column, &checks).map_err(|error| {
                    SchemaManifestError::Introspection(format!(
                        "column {}.{}: {error}",
                        table.name, column.name
                    ))
                })?;
                Ok(ColumnManifest {
                    name: column.name,
                    logical_type,
                    nullable: !column.not_null && column.primary_key == 0,
                })
            })
            .collect::<Result<Vec<_>, SchemaManifestError>>()?;
        columns.sort_by(|left, right| left.name.cmp(&right.name));

        let mut primary_key = raw
            .columns
            .get(&table.name)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|column| column.primary_key > 0)
            .map(|column| (column.primary_key, column.name))
            .collect::<Vec<_>>();
        primary_key.sort();
        let primary_key = primary_key.into_iter().map(|(_, name)| name).collect();

        let index_list = raw
            .index_lists
            .get(&table.name)
            .cloned()
            .unwrap_or_default();
        let mut unique_constraints = Vec::new();
        for index in index_list.iter().filter(|index| index.origin == "u") {
            let columns = raw
                .index_infos
                .get(&index.name)
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .map(|info| {
                    info.name.ok_or_else(|| {
                        SchemaManifestError::Introspection(format!(
                            "unique constraint {} has an expression column",
                            index.name
                        ))
                    })
                })
                .collect::<Result<Vec<_>, _>>()?;
            unique_constraints.push(UniqueConstraintManifest { columns });
        }
        unique_constraints.sort_by(|left, right| left.columns.cmp(&right.columns));

        let mut indexes = Vec::new();
        for index in raw.indexes.iter().filter(|index| index.table == table.name) {
            let parsed = parse_index_sql(&index.sql).map_err(|error| {
                SchemaManifestError::Introspection(format!("index {}: {error}", index.name))
            })?;
            let unique = index_list
                .iter()
                .find(|candidate| candidate.name == index.name)
                .is_some_and(|candidate| candidate.unique);
            indexes.push(IndexManifest {
                name: index.name.clone(),
                columns: parsed.columns,
                unique,
                predicate: parsed.predicate,
            });
        }
        indexes.sort_by(|left, right| left.name.cmp(&right.name));

        let mut checks = checks;
        checks.sort_by(|left, right| {
            (left.column.as_deref(), left.expression.as_str())
                .cmp(&(right.column.as_deref(), right.expression.as_str()))
        });

        let foreign_keys = group_foreign_keys(
            raw.foreign_keys
                .get(&table.name)
                .cloned()
                .unwrap_or_default(),
        );

        tables.push(TableManifest {
            name: table.name.clone(),
            scope: BackendScope::Shared,
            columns,
            primary_key,
            unique_constraints,
            indexes,
            checks,
            foreign_keys,
        });
    }
    tables.sort_by(|left, right| left.name.cmp(&right.name));

    let mut triggers = Vec::new();
    for trigger in &raw.triggers {
        let parsed =
            parse_trigger(&trigger.sql, &trigger.name, &trigger.table).map_err(|error| {
                SchemaManifestError::Introspection(format!("trigger {}: {error}", trigger.name))
            })?;
        triggers.push(parsed);
    }
    triggers.sort_by(|left, right| left.name.cmp(&right.name));

    Ok(SchemaManifest {
        schema_version,
        tables,
        triggers,
    })
}

fn group_foreign_keys(rows: Vec<RawForeignKey>) -> Vec<ForeignKeyManifest> {
    let mut grouped: BTreeMap<i64, Vec<RawForeignKey>> = BTreeMap::new();
    for row in rows {
        grouped.entry(row.id).or_default().push(row);
    }
    let mut keys = grouped
        .into_values()
        .map(|mut rows| {
            rows.sort_by_key(|row| row.seq);
            ForeignKeyManifest {
                columns: rows.iter().map(|row| row.from.clone()).collect(),
                referenced_table: rows
                    .first()
                    .map(|row| row.referenced_table.clone())
                    .unwrap_or_default(),
                referenced_columns: rows
                    .iter()
                    .map(|row| row.to.clone().unwrap_or_default())
                    .collect(),
                on_update: rows
                    .first()
                    .map(|row| row.on_update.clone())
                    .unwrap_or_default(),
                on_delete: rows
                    .first()
                    .map(|row| row.on_delete.clone())
                    .unwrap_or_default(),
            }
        })
        .collect::<Vec<_>>();
    keys.sort_by(|left, right| {
        (
            left.columns.as_slice(),
            left.referenced_table.as_str(),
            left.referenced_columns.as_slice(),
        )
            .cmp(&(
                right.columns.as_slice(),
                right.referenced_table.as_str(),
                right.referenced_columns.as_slice(),
            ))
    });
    keys
}

fn logical_type(column: &RawColumn, checks: &[CheckManifest]) -> Result<LogicalType, String> {
    let declared = column.declared_type.trim().to_ascii_uppercase();
    match declared.as_str() {
        "INTEGER" => {
            let boolean_check = format!("{} in(0,1)", column.name);
            let is_boolean = checks.iter().any(|check| {
                check
                    .column
                    .as_deref()
                    .is_none_or(|name| name == column.name)
                    && check.expression == boolean_check
            });
            Ok(if is_boolean {
                LogicalType::Boolean
            } else {
                LogicalType::Integer
            })
        }
        "REAL" => Ok(LogicalType::Real),
        "TEXT" => Ok(if column.name.ends_with("_json") {
            LogicalType::Json
        } else {
            LogicalType::Text
        }),
        "BLOB" => Ok(LogicalType::Blob),
        "TIMESTAMP" => Ok(LogicalType::Timestamp),
        other => Err(format!("unsupported declared type {other:?}")),
    }
}

struct ParsedIndex {
    columns: Vec<String>,
    predicate: Option<String>,
}

fn parse_index_sql(sql: &str) -> Result<ParsedIndex, String> {
    let sql = canonicalize(sql);
    let on = find_word_at_depth_zero(&sql, "on").ok_or_else(|| "missing ON clause".to_owned())?;
    let open = sql[on + 2..]
        .find('(')
        .map(|offset| on + 2 + offset)
        .ok_or_else(|| "missing index column list".to_owned())?;
    let close =
        matching_paren(&sql, open).ok_or_else(|| "unbalanced index column list".to_owned())?;
    let columns = split_top_level(&sql[open + 1..close], ',')
        .into_iter()
        .map(|column| column.trim().to_owned())
        .filter(|column| !column.is_empty())
        .collect();
    let rest = sql[close + 1..].trim();
    let predicate = if rest.is_empty() {
        None
    } else if let Some(rest) = rest.strip_prefix("where ") {
        Some(rest.trim().to_owned())
    } else {
        return Err(format!("unexpected index suffix {rest:?}"));
    };
    Ok(ParsedIndex { columns, predicate })
}

fn parse_table_checks(sql: &str) -> Result<Vec<CheckManifest>, String> {
    let sql = canonicalize(sql);
    let open = sql
        .find('(')
        .ok_or_else(|| "missing table body".to_owned())?;
    let close = matching_paren(&sql, open).ok_or_else(|| "unbalanced table body".to_owned())?;
    let body = &sql[open + 1..close];
    let mut checks = Vec::new();
    for segment in split_top_level(body, ',') {
        let segment = segment.trim();
        if segment.is_empty() {
            continue;
        }
        let first = first_word(segment);
        let table_level = matches!(
            first.as_str(),
            "constraint" | "primary" | "unique" | "check" | "foreign"
        );
        let column = if table_level {
            None
        } else {
            Some(unquote_identifier(first_word(segment).as_str()))
        };
        for expression in extract_check_expressions(segment)? {
            checks.push(CheckManifest {
                column: column.clone(),
                expression,
            });
        }
    }
    Ok(checks)
}

fn extract_check_expressions(segment: &str) -> Result<Vec<String>, String> {
    let bytes = segment.as_bytes();
    let mut expressions = Vec::new();
    let mut index = 0;
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    while index < bytes.len() {
        let ch = segment[index..].chars().next().unwrap();
        let length = ch.len_utf8();
        if let Some(active) = quote {
            if active == '[' {
                if ch == ']' {
                    quote = None;
                }
            } else if ch == active {
                if index + length < bytes.len() && segment[index + length..].starts_with(active) {
                    index += length * 2;
                    continue;
                }
                quote = None;
            }
            index += length;
            continue;
        }
        match ch {
            '\'' | '"' | '`' => {
                quote = Some(ch);
                index += length;
                continue;
            }
            '[' => {
                quote = Some('[');
                index += length;
                continue;
            }
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        if depth == 0 && is_word_at(segment, index, "check") {
            let after = index + "check".len();
            let rest = segment[after..].trim_start();
            if !rest.starts_with('(') {
                return Err("CHECK is not followed by a parenthesized expression".to_owned());
            }
            let open = after + (segment[after..].len() - rest.len());
            let close = matching_paren(segment, open)
                .ok_or_else(|| "unbalanced CHECK expression".to_owned())?;
            expressions.push(segment[open + 1..close].trim().to_owned());
            index = close + 1;
            continue;
        }
        index += length;
    }
    Ok(expressions)
}

fn parse_trigger(sql: &str, name: &str, table: &str) -> Result<TriggerManifest, String> {
    let sql = canonicalize(sql);
    let trigger = find_word_at_depth_zero(&sql, "trigger")
        .ok_or_else(|| "missing TRIGGER keyword".to_owned())?;
    let mut cursor = advance_word(&sql, trigger, "trigger");
    cursor = skip_whitespace(&sql, cursor);
    let name_end = read_identifier(&sql, cursor).1;
    cursor = skip_whitespace(&sql, name_end);

    let (timing_word, timing_end) = read_word(&sql, cursor);
    cursor = skip_whitespace(&sql, timing_end);
    let timing = match timing_word.as_str() {
        "before" | "after" => timing_word,
        "instead" => {
            let (of, of_end) = read_word(&sql, cursor);
            if of != "of" {
                return Err("INSTEAD is not followed by OF".to_owned());
            }
            cursor = skip_whitespace(&sql, of_end);
            "instead_of".to_owned()
        }
        other => return Err(format!("unexpected trigger timing {other:?}")),
    };
    let (event_word, event_end) = read_word(&sql, cursor);
    if !matches!(event_word.as_str(), "insert" | "update" | "delete") {
        return Err(format!("unexpected trigger event {event_word:?}"));
    }
    cursor = skip_whitespace(&sql, event_end);
    let mut update_columns = Vec::new();
    if event_word == "update" {
        let (maybe_of, of_end) = read_word(&sql, cursor);
        if maybe_of == "of" {
            let on = find_word_from(&sql, "on", of_end)
                .ok_or_else(|| "missing ON after UPDATE OF columns".to_owned())?;
            let columns_sql = sql[of_end..on].trim();
            update_columns = split_top_level(columns_sql, ',')
                .into_iter()
                .map(|column| unquote_identifier(&column))
                .collect();
            cursor = on;
        }
    }
    let (maybe_on, on_end) = read_word(&sql, cursor);
    if maybe_on != "on" {
        return Err(format!(
            "expected ON before trigger table, found {maybe_on:?}"
        ));
    }
    let after_on = skip_whitespace(&sql, on_end);
    let (parsed_table, table_end) = read_identifier(&sql, after_on);
    if parsed_table != table {
        return Err(format!(
            "trigger table {parsed_table:?} does not match sqlite_master table {table:?}"
        ));
    }
    cursor = skip_whitespace(&sql, table_end);

    let begin = find_word_from(&sql, "begin", cursor).ok_or_else(|| "missing BEGIN".to_owned())?;
    let when = find_word_from(&sql, "when", cursor);
    let condition = when
        .filter(|position| *position < begin)
        .map(|position| sql[position + 4..begin].trim().to_owned());
    let end = find_last_word(&sql, "end")
        .filter(|position| *position > begin)
        .ok_or_else(|| "missing END".to_owned())?;
    let body = sql[begin + 5..end].trim();
    let mut effects = Vec::new();
    for statement in split_top_level(body, ';') {
        let statement = statement.trim();
        if statement.is_empty() {
            continue;
        }
        effects.push(parse_trigger_statement(statement)?);
    }
    Ok(TriggerManifest {
        name: name.to_owned(),
        table: table.to_owned(),
        scope: BackendScope::Sqlite,
        mechanism: "sqlite_trigger".to_owned(),
        timing,
        event: event_word,
        update_columns,
        condition,
        effects,
    })
}

fn parse_trigger_statement(statement: &str) -> Result<TriggerEffect, String> {
    if let Some(rest) = strip_word_prefix(statement, "update") {
        let set = find_word_at_depth_zero(rest, "set")
            .ok_or_else(|| "UPDATE effect has no SET".to_owned())?;
        let table = unquote_identifier(rest[..set].trim());
        let after_set = &rest[set + 3..];
        let where_position = find_word_at_depth_zero(after_set, "where");
        let (assignments_sql, predicate) = match where_position {
            Some(position) => (
                after_set[..position].trim(),
                after_set[position + 5..].trim().to_owned(),
            ),
            None => (after_set.trim(), String::new()),
        };
        let mut assignments = Vec::new();
        for assignment in split_top_level(assignments_sql, ',') {
            let equals = find_char_at_depth_zero(&assignment, '=')
                .ok_or_else(|| format!("trigger assignment lacks '=': {assignment:?}"))?;
            let column = unquote_identifier(assignment[..equals].trim());
            let value = assignment[equals + 1..].trim();
            assignments.push(classify_assignment(&column, value)?);
        }
        return Ok(TriggerEffect::Update {
            table,
            assignments,
            predicate,
        });
    }
    if let Some(rest) = strip_phrase_prefix(statement, "insert into") {
        let open = rest
            .find('(')
            .ok_or_else(|| "INSERT effect has no column list".to_owned())?;
        let table = unquote_identifier(rest[..open].trim());
        let close =
            matching_paren(rest, open).ok_or_else(|| "unbalanced INSERT column list".to_owned())?;
        let columns = split_top_level(&rest[open + 1..close], ',')
            .into_iter()
            .map(|column| unquote_identifier(&column))
            .collect();
        let after_columns = &rest[close + 1..];
        let select = find_word_at_depth_zero(after_columns, "select")
            .ok_or_else(|| "INSERT effect has no SELECT".to_owned())?;
        let after_select = &after_columns[select + 6..];
        let where_position = find_word_at_depth_zero(after_select, "where")
            .ok_or_else(|| "INSERT effect has no guard".to_owned())?;
        let values = split_top_level(after_select[..where_position].trim(), ',')
            .into_iter()
            .map(|value| value.trim().to_owned())
            .collect();
        let guard = after_select[where_position + 5..].trim().to_owned();
        return Ok(TriggerEffect::InsertIfAbsent {
            table,
            columns,
            values,
            guard,
        });
    }
    Err(format!("unsupported trigger effect {statement:?}"))
}

fn classify_assignment(column: &str, value: &str) -> Result<TriggerAssignment, String> {
    if value == "current_timestamp" || value == "datetime('now')" {
        return Ok(TriggerAssignment::SetTimestamp {
            column: column.to_owned(),
        });
    }
    let prefix = format!("{column} + ");
    if let Some(rhs) = value.strip_prefix(&prefix) {
        if let Ok(delta) = rhs.parse::<i64>() {
            return Ok(TriggerAssignment::Increment {
                column: column.to_owned(),
                delta,
            });
        }
        if rhs.starts_with("new.") || rhs.starts_with("old.") {
            return Ok(TriggerAssignment::AddField {
                column: column.to_owned(),
                source: rhs.to_owned(),
            });
        }
    }
    Err(format!("unsupported trigger assignment {column} = {value}"))
}

fn canonicalize(sql: &str) -> String {
    let mut output = String::new();
    let mut pending_space = false;
    let mut index = 0;
    let bytes = sql.as_bytes();
    while index < bytes.len() {
        let ch = sql[index..].chars().next().unwrap();
        let length = ch.len_utf8();
        if ch == '-' && sql[index + length..].starts_with('-') {
            index += length + 1;
            while index < bytes.len() {
                let next = sql[index..].chars().next().unwrap();
                index += next.len_utf8();
                if next == '\n' {
                    break;
                }
            }
            pending_space = true;
            continue;
        }
        if ch == '/' && sql[index + length..].starts_with('*') {
            index += length + 1;
            while index < bytes.len() {
                if sql[index..].starts_with("*/") {
                    index += 2;
                    break;
                }
                let next = sql[index..].chars().next().unwrap();
                index += next.len_utf8();
            }
            pending_space = true;
            continue;
        }
        if ch.is_whitespace() {
            pending_space = true;
            index += length;
            continue;
        }
        if matches!(ch, '\'' | '"' | '`') || ch == '[' {
            if pending_space && !output.is_empty() && !output.ends_with(['(', ',']) {
                output.push(' ');
            }
            pending_space = false;
            let closing = if ch == '[' { ']' } else { ch };
            output.push(ch);
            index += length;
            while index < bytes.len() {
                let next = sql[index..].chars().next().unwrap();
                let next_length = next.len_utf8();
                output.push(next);
                index += next_length;
                if next == closing {
                    if closing != ']' && sql[index..].starts_with(closing) {
                        output.push(closing);
                        index += next_length;
                        continue;
                    }
                    break;
                }
            }
            continue;
        }
        let lower = ch.to_ascii_lowercase();
        if matches!(lower, '(' | ')' | ',') {
            while output.ends_with(' ') {
                output.pop();
            }
            pending_space = false;
            output.push(lower);
            index += length;
            continue;
        }
        if pending_space && !output.is_empty() && !output.ends_with(['(', ',']) {
            output.push(' ');
        }
        pending_space = false;
        output.push(lower);
        index += length;
    }
    output.trim().to_owned()
}

fn split_top_level(input: &str, separator: char) -> Vec<String> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    let mut index = 0;
    while index < input.len() {
        let ch = input[index..].chars().next().unwrap();
        let length = ch.len_utf8();
        if let Some(active) = quote {
            if ch == active {
                if index + length < input.len() && input[index + length..].starts_with(active) {
                    index += length * 2;
                    continue;
                }
                quote = None;
            } else if active == '[' && ch == ']' {
                quote = None;
            }
            index += length;
            continue;
        }
        if matches!(ch, '\'' | '"' | '`') {
            quote = Some(ch);
        } else if ch == '[' {
            quote = Some('[');
        } else if ch == '(' {
            depth += 1;
        } else if ch == ')' {
            depth -= 1;
        } else if ch == separator && depth == 0 {
            parts.push(input[start..index].trim().to_owned());
            start = index + length;
        }
        index += length;
    }
    parts.push(input[start..].trim().to_owned());
    parts
}

fn matching_paren(input: &str, open: usize) -> Option<usize> {
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    let mut index = open;
    while index < input.len() {
        let ch = input[index..].chars().next().unwrap();
        let length = ch.len_utf8();
        if let Some(active) = quote {
            if ch == active {
                if index + length < input.len() && input[index + length..].starts_with(active) {
                    index += length * 2;
                    continue;
                }
                quote = None;
            } else if active == '[' && ch == ']' {
                quote = None;
            }
            index += length;
            continue;
        }
        if matches!(ch, '\'' | '"' | '`') {
            quote = Some(ch);
        } else if ch == '[' {
            quote = Some('[');
        } else if ch == '(' {
            depth += 1;
        } else if ch == ')' {
            depth -= 1;
            if depth == 0 {
                return Some(index);
            }
        }
        index += length;
    }
    None
}

fn find_word_at_depth_zero(input: &str, word: &str) -> Option<usize> {
    find_word_from(input, word, 0)
}

fn find_word_from(input: &str, word: &str, start: usize) -> Option<usize> {
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    let mut index = start;
    while index < input.len() {
        let ch = input[index..].chars().next().unwrap();
        let length = ch.len_utf8();
        if let Some(active) = quote {
            if ch == active {
                if index + length < input.len() && input[index + length..].starts_with(active) {
                    index += length * 2;
                    continue;
                }
                quote = None;
            } else if active == '[' && ch == ']' {
                quote = None;
            }
            index += length;
            continue;
        }
        if matches!(ch, '\'' | '"' | '`') {
            quote = Some(ch);
        } else if ch == '[' {
            quote = Some('[');
        } else if ch == '(' {
            depth += 1;
        } else if ch == ')' {
            depth -= 1;
        } else if depth == 0 && is_word_at(input, index, word) {
            return Some(index);
        }
        index += length;
    }
    None
}

fn find_last_word(input: &str, word: &str) -> Option<usize> {
    let mut found = None;
    let mut start = 0;
    while let Some(position) = find_word_from(input, word, start) {
        found = Some(position);
        start = position + word.len();
    }
    found
}

fn is_word_at(input: &str, index: usize, word: &str) -> bool {
    if index + word.len() > input.len() {
        return false;
    }
    if !input[index..].starts_with(word) {
        return false;
    }
    let before_ok = index == 0
        || input[..index]
            .chars()
            .next_back()
            .is_none_or(|ch| !is_identifier_char(ch));
    let after = index + word.len();
    let after_ok = after == input.len()
        || input[after..]
            .chars()
            .next()
            .is_none_or(|ch| !is_identifier_char(ch));
    before_ok && after_ok
}

fn is_identifier_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || matches!(ch, '_' | '$')
}

fn advance_word(_input: &str, start: usize, word: &str) -> usize {
    start + word.len()
}

fn skip_whitespace(input: &str, start: usize) -> usize {
    let mut index = start;
    while index < input.len() {
        let ch = input[index..].chars().next().unwrap();
        if ch.is_whitespace() {
            index += ch.len_utf8();
        } else {
            break;
        }
    }
    index
}

fn read_word(input: &str, start: usize) -> (String, usize) {
    let start = skip_whitespace(input, start);
    let mut index = start;
    while index < input.len() {
        let ch = input[index..].chars().next().unwrap();
        if is_identifier_char(ch) {
            index += ch.len_utf8();
        } else {
            break;
        }
    }
    (input[start..index].to_owned(), index)
}

fn read_identifier(input: &str, start: usize) -> (String, usize) {
    let start = skip_whitespace(input, start);
    let mut index = start;
    let first = input[start..].chars().next();
    match first {
        Some('"') | Some('`') | Some('[') => {
            let closing = if first == Some('[') {
                ']'
            } else {
                first.unwrap()
            };
            index += 1;
            while index < input.len() {
                let ch = input[index..].chars().next().unwrap();
                index += ch.len_utf8();
                if ch == closing {
                    break;
                }
            }
            (unquote_identifier(&input[start..index]), index)
        }
        _ => read_word(input, start),
    }
}

fn first_word(input: &str) -> String {
    let input = input.trim();
    let mut index = 0;
    for ch in input.chars() {
        if ch.is_whitespace() || ch == '(' {
            break;
        }
        index += ch.len_utf8();
    }
    input[..index].to_owned()
}

fn unquote_identifier(input: &str) -> String {
    let input = input.trim();
    if input.len() >= 2 {
        let first = input.chars().next().unwrap();
        let last = input.chars().next_back().unwrap();
        if (first == '"' && last == '"')
            || (first == '`' && last == '`')
            || (first == '[' && last == ']')
        {
            return input[1..input.len() - 1]
                .replace(&format!("{first}{first}"), &first.to_string());
        }
    }
    input.to_owned()
}

fn strip_word_prefix<'a>(input: &'a str, word: &str) -> Option<&'a str> {
    let rest = input.strip_prefix(word)?;
    if rest.starts_with(char::is_whitespace) {
        Some(rest.trim_start())
    } else {
        None
    }
}

fn strip_phrase_prefix<'a>(input: &'a str, phrase: &str) -> Option<&'a str> {
    let rest = input.strip_prefix(phrase)?;
    if rest.starts_with(char::is_whitespace) {
        Some(rest.trim_start())
    } else {
        None
    }
}

fn find_char_at_depth_zero(input: &str, needle: char) -> Option<usize> {
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    let mut index = 0;
    while index < input.len() {
        let ch = input[index..].chars().next().unwrap();
        let length = ch.len_utf8();
        if let Some(active) = quote {
            if ch == active {
                if index + length < input.len() && input[index + length..].starts_with(active) {
                    index += length * 2;
                    continue;
                }
                quote = None;
            } else if active == '[' && ch == ']' {
                quote = None;
            }
            index += length;
            continue;
        }
        if matches!(ch, '\'' | '"' | '`') {
            quote = Some(ch);
        } else if ch == '[' {
            quote = Some('[');
        } else if ch == '(' {
            depth += 1;
        } else if ch == ')' {
            depth -= 1;
        } else if ch == needle && depth == 0 {
            return Some(index);
        }
        index += length;
    }
    None
}

#[cfg(feature = "postgres")]
mod postgres {
    use super::*;
    use crate::db::contract::BackendKind;

    pub(super) async fn validate(
        expected: &SchemaManifest,
        database: &Database,
    ) -> Result<SchemaManifestReport, SchemaManifestError> {
        MigrationRunner::validate_embedded_postgres_checksums()
            .map_err(|error| SchemaManifestError::Migration(error.to_string()))?;
        let expected_head = postgres_migrations_head()?;
        let (live, mut drift) = introspect(database, expected).await?;
        if live.schema_version != expected_head {
            return Err(SchemaManifestError::Migration(format!(
                "live PostgreSQL schema head {} does not match migration head {expected_head}",
                live.schema_version
            )));
        }
        let mut expected = normalize_expected(expected);
        expected.schema_version = expected_head;
        drift.extend(collect_drift_for_backend(
            &expected,
            &live,
            BackendKind::PostgreSql,
        ));
        if !drift.is_empty() {
            return Err(SchemaManifestError::Drift(drift.join("; ")));
        }
        Ok(report(&live))
    }

    pub(super) fn postgres_migrations_head() -> Result<i64, SchemaManifestError> {
        let migrations = MigrationRunner::postgres_migrations();
        let head = migrations
            .last()
            .map(|migration| i64::from(migration.version))
            .unwrap_or(0);
        if migrations.len() != 4 || head != 90 {
            return Err(SchemaManifestError::Migration(format!(
                "expected 4 PostgreSQL migrations with head 90, found {} with head {head}",
                migrations.len()
            )));
        }
        Ok(head)
    }

    async fn introspect(
        database: &Database,
        expected: &SchemaManifest,
    ) -> Result<(SchemaManifest, Vec<String>), SchemaManifestError> {
        let lease = database
            .postgres_lease("schema manifest introspection")
            .await?;
        let client = lease.client();
        let schema: String = client
            .query_one("SELECT current_schema()", &[])
            .await
            .map_err(|_| query_failure("current schema"))?
            .get(0);
        let schema_version: i64 = client
            .query_one("SELECT COALESCE(MAX(version), 0) FROM _migrations", &[])
            .await
            .map_err(|_| query_failure("migration ledger"))?
            .get(0);
        let mut drift = Vec::new();
        let mut tables = BTreeMap::<String, TableManifest>::new();
        let table_rows = client
            .query(
                "SELECT c.relname::text \
                 FROM pg_class AS c \
                 JOIN pg_namespace AS n ON n.oid = c.relnamespace \
                 WHERE n.nspname = current_schema() AND c.relkind IN ('r', 'p') \
                 ORDER BY c.relname",
                &[],
            )
            .await
            .map_err(|_| query_failure("table catalog"))?;
        for row in table_rows {
            let name: String = row.get(0);
            tables.insert(
                name.clone(),
                TableManifest {
                    name,
                    scope: BackendScope::Shared,
                    columns: Vec::new(),
                    primary_key: Vec::new(),
                    unique_constraints: Vec::new(),
                    indexes: Vec::new(),
                    checks: Vec::new(),
                    foreign_keys: Vec::new(),
                },
            );
        }

        let expected_tables: BTreeMap<&str, &TableManifest> = expected
            .tables
            .iter()
            .map(|table| (table.name.as_str(), table))
            .collect();
        let column_rows = client
            .query(
                "SELECT c.relname::text, a.attname::text, \
                 format_type(a.atttypid, a.atttypmod), NOT a.attnotnull \
                 FROM pg_attribute AS a \
                 JOIN pg_class AS c ON c.oid = a.attrelid \
                 JOIN pg_namespace AS n ON n.oid = c.relnamespace \
                 WHERE n.nspname = current_schema() AND c.relkind IN ('r', 'p') \
                   AND a.attnum > 0 AND NOT a.attisdropped \
                 ORDER BY c.relname, a.attnum",
                &[],
            )
            .await
            .map_err(|_| query_failure("column catalog"))?;
        for row in column_rows {
            let table_name: String = row.get(0);
            let column_name: String = row.get(1);
            let postgres_type: String = row.get(2);
            let nullable: bool = row.get(3);
            let expected_column = expected_tables.get(table_name.as_str()).and_then(|table| {
                table
                    .columns
                    .iter()
                    .find(|column| column.name == column_name)
            });
            if let Some(expected_column) = expected_column
                && !type_matches(expected_column.logical_type, &postgres_type)
            {
                drift.push(format!(
                    "column {table_name}.{column_name} PostgreSQL type {postgres_type:?} does not match logical type {:?}",
                    expected_column.logical_type
                ));
            }
            let column = ColumnManifest {
                name: column_name,
                logical_type: logical_type(&postgres_type, expected_column),
                nullable,
            };
            if let Some(table) = tables.get_mut(&table_name) {
                table.columns.push(column);
            }
        }

        let key_rows = client
            .query(
                "SELECT t.relname::text, con.contype::text, \
                 ARRAY(SELECT a.attname::text \
                       FROM unnest(con.conkey) WITH ORDINALITY AS key(attnum, ord) \
                       JOIN pg_attribute AS a \
                         ON a.attrelid = con.conrelid AND a.attnum = key.attnum \
                       ORDER BY key.ord), con.convalidated \
                 FROM pg_constraint AS con \
                 JOIN pg_class AS t ON t.oid = con.conrelid \
                 JOIN pg_namespace AS n ON n.oid = t.relnamespace \
                 WHERE n.nspname = current_schema() AND con.contype IN ('p', 'u') \
                 ORDER BY t.relname, con.contype, con.conname",
                &[],
            )
            .await
            .map_err(|_| query_failure("primary/unique constraint catalog"))?;
        for row in key_rows {
            let table_name: String = row.get(0);
            let kind: String = row.get(1);
            let columns: Vec<String> = row.get(2);
            let validated: bool = row.get(3);
            if !validated {
                drift.push(format!(
                    "table {table_name} has an unvalidated {kind} constraint"
                ));
            }
            if let Some(table) = tables.get_mut(&table_name) {
                match kind.as_str() {
                    "p" => table.primary_key = columns,
                    "u" => table
                        .unique_constraints
                        .push(UniqueConstraintManifest { columns }),
                    _ => unreachable!("catalog query restricts constraint kind"),
                }
            }
        }

        let check_rows = client
            .query(
                "SELECT t.relname::text, \
                 pg_get_expr(con.conbin, con.conrelid, true), con.convalidated \
                 FROM pg_constraint AS con \
                 JOIN pg_class AS t ON t.oid = con.conrelid \
                 JOIN pg_namespace AS n ON n.oid = t.relnamespace \
                 WHERE n.nspname = current_schema() AND con.contype = 'c' \
                 ORDER BY t.relname, con.conname",
                &[],
            )
            .await
            .map_err(|_| query_failure("check constraint catalog"))?;
        for row in check_rows {
            let table_name: String = row.get(0);
            let expression: Option<String> = row.get(1);
            let validated: bool = row.get(2);
            if !validated {
                drift.push(format!(
                    "table {table_name} has an unvalidated check constraint"
                ));
            }
            let expression = expression.ok_or_else(|| {
                SchemaManifestError::Drift(format!(
                    "table {table_name} has a check constraint whose expression cannot be read"
                ))
            })?;
            if let Some(table) = tables.get_mut(&table_name) {
                // PostgreSQL's generated baseline places every manifest check
                // at table scope. The SQLite column/table annotation is not
                // represented distinctly by pg_constraint, so parity compares
                // the actual expression and its multiplicity.
                table.checks.push(CheckManifest {
                    column: None,
                    expression: normalize_expression(&expression),
                });
            }
        }

        let foreign_key_rows = client
            .query(
                "SELECT t.relname::text, \
                 ARRAY(SELECT a.attname::text \
                       FROM unnest(con.conkey) WITH ORDINALITY AS key(attnum, ord) \
                       JOIN pg_attribute AS a \
                         ON a.attrelid = con.conrelid AND a.attnum = key.attnum \
                       ORDER BY key.ord), \
                 ref.relname::text, ref_n.nspname::text, \
                 ARRAY(SELECT a.attname::text \
                       FROM unnest(con.confkey) WITH ORDINALITY AS key(attnum, ord) \
                       JOIN pg_attribute AS a \
                         ON a.attrelid = con.confrelid AND a.attnum = key.attnum \
                       ORDER BY key.ord), \
                 con.confupdtype::text, con.confdeltype::text, con.convalidated \
                 FROM pg_constraint AS con \
                 JOIN pg_class AS t ON t.oid = con.conrelid \
                 JOIN pg_namespace AS n ON n.oid = t.relnamespace \
                 JOIN pg_class AS ref ON ref.oid = con.confrelid \
                 JOIN pg_namespace AS ref_n ON ref_n.oid = ref.relnamespace \
                 WHERE n.nspname = current_schema() AND con.contype = 'f' \
                 ORDER BY t.relname, con.conname",
                &[],
            )
            .await
            .map_err(|_| query_failure("foreign key catalog"))?;
        for row in foreign_key_rows {
            let table_name: String = row.get(0);
            let columns: Vec<String> = row.get(1);
            let mut referenced_table: String = row.get(2);
            let referenced_schema: String = row.get(3);
            let referenced_columns: Vec<String> = row.get(4);
            let on_update: String = row.get(5);
            let on_delete: String = row.get(6);
            let validated: bool = row.get(7);
            if referenced_schema != schema {
                referenced_table = format!("{referenced_schema}.{referenced_table}");
            }
            if !validated {
                drift.push(format!("table {table_name} has an unvalidated foreign key"));
            }
            if let Some(table) = tables.get_mut(&table_name) {
                table.foreign_keys.push(ForeignKeyManifest {
                    columns,
                    referenced_table,
                    referenced_columns,
                    on_update: action(&on_update),
                    on_delete: action(&on_delete),
                });
            }
        }

        let index_rows = client
            .query(
                "SELECT t.relname::text, index_class.relname::text, i.indisunique, \
                 i.indisvalid, i.indisready, \
                 ARRAY(SELECT pg_get_indexdef(i.indexrelid, key.position::integer, true) || \
                              CASE WHEN (i.indoption[key.position::integer - 1] & 1) = 1 \
                                   THEN ' desc' ELSE '' END \
                       FROM generate_series(1, i.indnatts::integer) AS key(position) \
                       ORDER BY key.position), \
                 pg_get_expr(i.indpred, i.indrelid, true) \
                 FROM pg_index AS i \
                 JOIN pg_class AS t ON t.oid = i.indrelid \
                 JOIN pg_namespace AS n ON n.oid = t.relnamespace \
                 JOIN pg_class AS index_class ON index_class.oid = i.indexrelid \
                 WHERE n.nspname = current_schema() \
                   AND NOT EXISTS (SELECT 1 FROM pg_constraint AS con \
                                   WHERE con.conindid = i.indexrelid \
                                     AND con.contype IN ('p', 'u')) \
                 ORDER BY t.relname, index_class.relname",
                &[],
            )
            .await
            .map_err(|_| query_failure("index catalog"))?;
        for row in index_rows {
            let table_name: String = row.get(0);
            let name: String = row.get(1);
            let unique: bool = row.get(2);
            let valid: bool = row.get(3);
            let ready: bool = row.get(4);
            let columns: Vec<String> = row.get(5);
            let predicate: Option<String> = row.get(6);
            if !valid || !ready {
                drift.push(format!("index {name} is not valid and ready"));
            }
            if let Some(table) = tables.get_mut(&table_name) {
                table.indexes.push(IndexManifest {
                    name,
                    columns: columns
                        .iter()
                        .map(|column| normalize_expression(column))
                        .collect(),
                    unique,
                    predicate: predicate.map(|expression| normalize_expression(&expression)),
                });
            }
        }

        let trigger_rows = client
            .query(
                "SELECT tg.tgname::text, t.relname::text, tg.tgtype::integer, \
                 ARRAY(SELECT a.attname::text \
                       FROM unnest(tg.tgattr) WITH ORDINALITY AS attr(attnum, ord) \
                       JOIN pg_attribute AS a \
                         ON a.attrelid = tg.tgrelid AND a.attnum = attr.attnum \
                       ORDER BY attr.ord), \
                 p.prosrc, lang.lanname::text, tg.tgenabled::text \
                 FROM pg_trigger AS tg \
                 JOIN pg_class AS t ON t.oid = tg.tgrelid \
                 JOIN pg_namespace AS n ON n.oid = t.relnamespace \
                 JOIN pg_proc AS p ON p.oid = tg.tgfoid \
                 JOIN pg_language AS lang ON lang.oid = p.prolang \
                 WHERE n.nspname = current_schema() AND NOT tg.tgisinternal \
                 ORDER BY tg.tgname",
                &[],
            )
            .await
            .map_err(|_| query_failure("trigger catalog"))?;
        let mut triggers = Vec::new();
        for row in trigger_rows {
            let name: String = row.get(0);
            let table: String = row.get(1);
            let trigger_type: i32 = row.get(2);
            let update_columns: Vec<String> = row.get(3);
            let source: String = row.get(4);
            let language: String = row.get(5);
            let enabled: String = row.get(6);
            if trigger_type & 1 == 0 {
                drift.push(format!("trigger {name} is not a row-level trigger"));
            }
            if !matches!(enabled.as_str(), "O" | "A") {
                drift.push(format!("trigger {name} is disabled for ordinary sessions"));
            }
            let timing = if trigger_type & 64 != 0 {
                "instead_of"
            } else if trigger_type & 2 != 0 {
                "before"
            } else {
                "after"
            };
            let events = [
                (4, "insert"),
                (16, "update"),
                (8, "delete"),
                (32, "truncate"),
            ]
            .into_iter()
            .filter_map(|(bit, event)| (trigger_type & bit != 0).then_some(event))
            .collect::<Vec<_>>();
            let event = events.join("_or_");
            let (condition, effects) = match parse_function_body(&source) {
                Ok(parsed) => parsed,
                Err(detail) => {
                    drift.push(format!(
                        "trigger {name} effect could not be verified from pg_proc.prosrc: {detail}"
                    ));
                    (None, Vec::new())
                }
            };
            if language != "plpgsql" {
                drift.push(format!("trigger {name} does not use PL/pgSQL"));
            }
            triggers.push(TriggerManifest {
                name,
                table,
                scope: BackendScope::Shared,
                mechanism: "postgresql_trigger".to_owned(),
                timing: timing.to_owned(),
                event,
                update_columns,
                condition: condition.map(|value| normalize_expression(&value)),
                effects: normalize_effects(effects),
            });
        }

        let mut tables = tables.into_values().collect::<Vec<_>>();
        for table in &mut tables {
            table
                .columns
                .sort_by(|left, right| left.name.cmp(&right.name));
            table
                .unique_constraints
                .sort_by(|left, right| left.columns.cmp(&right.columns));
            table
                .indexes
                .sort_by(|left, right| left.name.cmp(&right.name));
            table.checks.sort_by(|left, right| {
                (left.column.as_deref(), left.expression.as_str())
                    .cmp(&(right.column.as_deref(), right.expression.as_str()))
            });
            table.foreign_keys.sort_by(|left, right| {
                (
                    left.columns.as_slice(),
                    left.referenced_table.as_str(),
                    left.referenced_columns.as_slice(),
                    left.on_update.as_str(),
                    left.on_delete.as_str(),
                )
                    .cmp(&(
                        right.columns.as_slice(),
                        right.referenced_table.as_str(),
                        right.referenced_columns.as_slice(),
                        right.on_update.as_str(),
                        right.on_delete.as_str(),
                    ))
            });
        }
        triggers.sort_by(|left, right| left.name.cmp(&right.name));
        Ok((
            SchemaManifest {
                schema_version,
                tables,
                triggers,
            },
            drift,
        ))
    }

    fn query_failure(context: &str) -> SchemaManifestError {
        SchemaManifestError::Introspection(format!("PostgreSQL {context} query failed"))
    }

    fn action(value: &str) -> String {
        match value {
            "a" => "NO ACTION",
            "r" => "RESTRICT",
            "c" => "CASCADE",
            "n" => "SET NULL",
            "d" => "SET DEFAULT",
            _ => "UNKNOWN",
        }
        .to_owned()
    }

    fn type_matches(logical: LogicalType, postgres_type: &str) -> bool {
        let value = postgres_type.trim().to_ascii_lowercase();
        match logical {
            LogicalType::Integer => matches!(value.as_str(), "smallint" | "integer" | "bigint"),
            LogicalType::Real => matches!(value.as_str(), "real" | "double precision"),
            LogicalType::Text => {
                value == "text"
                    || value.starts_with("character varying")
                    || value.starts_with("character(")
            }
            LogicalType::Blob => value == "bytea",
            LogicalType::Boolean => value == "boolean",
            LogicalType::Timestamp => value == "text" || value.starts_with("timestamp"),
            LogicalType::Json => matches!(value.as_str(), "text" | "json" | "jsonb"),
        }
    }

    fn logical_type(postgres_type: &str, expected: Option<&ColumnManifest>) -> LogicalType {
        if let Some(expected) = expected
            && type_matches(expected.logical_type, postgres_type)
        {
            return expected.logical_type;
        }
        let value = postgres_type.trim().to_ascii_lowercase();
        match value.as_str() {
            "smallint" | "integer" | "bigint" => LogicalType::Integer,
            "real" | "double precision" => LogicalType::Real,
            "bytea" => LogicalType::Blob,
            "boolean" => LogicalType::Boolean,
            "json" | "jsonb" => LogicalType::Json,
            value if value.starts_with("timestamp") => LogicalType::Timestamp,
            _ => LogicalType::Text,
        }
    }

    fn normalize_expected(manifest: &SchemaManifest) -> SchemaManifest {
        let mut normalized = manifest.clone();
        normalized
            .tables
            .retain(|table| table.scope != BackendScope::Sqlite);
        for table in &mut normalized.tables {
            table.scope = BackendScope::Shared;
            let boolean_columns = table
                .columns
                .iter()
                .filter(|column| column.logical_type == LogicalType::Boolean)
                .map(|column| column.name.clone())
                .collect::<Vec<_>>();
            for check in &mut table.checks {
                check.column = None;
                check.expression = translate_schema_expression(&check.expression, &boolean_columns);
            }
            table
                .checks
                .sort_by(|left, right| left.expression.cmp(&right.expression));
            table.foreign_keys.sort_by(|left, right| {
                (
                    left.columns.as_slice(),
                    left.referenced_table.as_str(),
                    left.referenced_columns.as_slice(),
                    left.on_update.as_str(),
                    left.on_delete.as_str(),
                )
                    .cmp(&(
                        right.columns.as_slice(),
                        right.referenced_table.as_str(),
                        right.referenced_columns.as_slice(),
                        right.on_update.as_str(),
                        right.on_delete.as_str(),
                    ))
            });
            for index in &mut table.indexes {
                index.columns = index
                    .columns
                    .iter()
                    .map(|column| normalize_expression(column))
                    .collect();
                index.predicate = index
                    .predicate
                    .as_deref()
                    .map(|predicate| translate_schema_expression(predicate, &boolean_columns));
            }
        }
        for trigger in &mut normalized.triggers {
            trigger.scope = BackendScope::Shared;
            trigger.mechanism = "postgresql_trigger".to_owned();
            trigger.condition = trigger
                .condition
                .as_deref()
                .map(translate_trigger_expression);
            trigger.effects = normalize_expected_effects(&trigger.effects);
        }
        normalized
    }

    fn translate_schema_expression(expression: &str, boolean_columns: &[String]) -> String {
        let mut translated = canonicalize(expression);
        for column in boolean_columns {
            translated = translated
                .replace(
                    &format!("{column} in(0,1)"),
                    &format!("{column} in(false,true)"),
                )
                .replace(
                    &format!("{column} in (0, 1)"),
                    &format!("{column} in(false,true)"),
                );
            for (operator, zero, one) in [
                (" = ", " = false", " = true"),
                ("=", "=false", "=true"),
                (" <> ", " <> false", " <> true"),
                ("<>", "<>false", "<>true"),
                (" != ", " != false", " != true"),
                ("!=", "!=false", "!=true"),
            ] {
                translated = translated
                    .replace(&format!("{column}{operator}0"), &format!("{column}{zero}"))
                    .replace(&format!("{column}{operator}1"), &format!("{column}{one}"));
            }
        }
        translated = translate_glob(&translated);
        normalize_expression(&translated)
    }

    fn translate_glob(expression: &str) -> String {
        let mut value = expression.to_owned();
        while let Some(operator) = value.find(" glob '") {
            let mut start = operator;
            while start > 0 {
                let byte = value.as_bytes()[start - 1];
                if byte.is_ascii_alphanumeric() || byte == b'_' {
                    start -= 1;
                } else {
                    break;
                }
            }
            if start == operator {
                return value;
            }
            let pattern_start = operator + " glob ".len() + 1;
            let Some(relative_end) = value[pattern_start..].find('\'') else {
                return value;
            };
            let pattern_end = pattern_start + relative_end;
            let regex = glob_regex(&value[pattern_start..pattern_end]);
            let replacement = format!("{} ~ '{regex}'", &value[start..start + operator - start]);
            value.replace_range(start..pattern_end + 1, &replacement);
        }
        value
    }

    fn glob_regex(pattern: &str) -> String {
        let chars = pattern.chars().collect::<Vec<_>>();
        let mut fragments = Vec::<String>::new();
        let mut index = 0;
        while index < chars.len() {
            match chars[index] {
                '*' => {
                    fragments.push(".*".to_owned());
                    index += 1;
                }
                '?' => {
                    fragments.push(".".to_owned());
                    index += 1;
                }
                '[' => {
                    let Some(relative_end) = chars[index + 1..].iter().position(|ch| *ch == ']')
                    else {
                        return pattern.to_owned();
                    };
                    let end = index + 1 + relative_end;
                    let mut content = chars[index + 1..end].iter().collect::<String>();
                    if content.starts_with('!') {
                        content.replace_range(..1, "^");
                    }
                    fragments.push(format!("[{content}]"));
                    index = end + 1;
                }
                ch => {
                    if ".^$+{}()|\\[]".contains(ch) {
                        fragments.push(format!("\\{ch}"));
                    } else {
                        fragments.push(ch.to_string());
                    }
                    index += 1;
                }
            }
        }
        let mut compressed = Vec::new();
        let mut index = 0;
        while index < fragments.len() {
            let mut end = index + 1;
            while end < fragments.len() && fragments[end] == fragments[index] {
                end += 1;
            }
            let fragment = &fragments[index];
            if end - index > 1 && fragment.starts_with('[') {
                compressed.push(format!("{fragment}{{{}}}", end - index));
            } else {
                compressed.extend(fragments[index..end].iter().cloned());
            }
            index = end;
        }
        format!("^{}$", compressed.concat())
    }

    fn normalize_expected_effects(effects: &[TriggerEffect]) -> Vec<TriggerEffect> {
        effects
            .iter()
            .map(|effect| match effect {
                TriggerEffect::Update {
                    table,
                    assignments,
                    predicate,
                } => TriggerEffect::Update {
                    table: table.clone(),
                    assignments: assignments
                        .iter()
                        .map(|assignment| match assignment {
                            TriggerAssignment::Increment { column, delta } => {
                                TriggerAssignment::Increment {
                                    column: column.clone(),
                                    delta: *delta,
                                }
                            }
                            TriggerAssignment::AddField { column, source } => {
                                TriggerAssignment::AddField {
                                    column: column.clone(),
                                    source: translate_trigger_expression(source),
                                }
                            }
                            TriggerAssignment::SetTimestamp { column } => {
                                TriggerAssignment::SetTimestamp {
                                    column: column.clone(),
                                }
                            }
                        })
                        .collect(),
                    predicate: translate_trigger_expression(predicate),
                },
                TriggerEffect::InsertIfAbsent {
                    table,
                    columns,
                    values,
                    guard,
                } => TriggerEffect::InsertIfAbsent {
                    table: table.clone(),
                    columns: columns.clone(),
                    values: values
                        .iter()
                        .map(|value| translate_trigger_expression(value))
                        .collect(),
                    guard: translate_trigger_expression(guard),
                },
            })
            .collect()
    }

    fn normalize_effects(effects: Vec<TriggerEffect>) -> Vec<TriggerEffect> {
        effects
            .into_iter()
            .map(|effect| match effect {
                TriggerEffect::Update {
                    table,
                    assignments,
                    predicate,
                } => TriggerEffect::Update {
                    table,
                    assignments: assignments
                        .into_iter()
                        .map(|assignment| match assignment {
                            TriggerAssignment::Increment { column, delta } => {
                                TriggerAssignment::Increment { column, delta }
                            }
                            TriggerAssignment::AddField { column, source } => {
                                TriggerAssignment::AddField {
                                    column,
                                    source: normalize_expression(&source),
                                }
                            }
                            TriggerAssignment::SetTimestamp { column } => {
                                TriggerAssignment::SetTimestamp { column }
                            }
                        })
                        .collect(),
                    predicate: normalize_expression(&predicate),
                },
                TriggerEffect::InsertIfAbsent {
                    table,
                    columns,
                    values,
                    guard,
                } => TriggerEffect::InsertIfAbsent {
                    table,
                    columns,
                    values: values
                        .iter()
                        .map(|value| normalize_expression(value))
                        .collect(),
                    guard: normalize_expression(&guard),
                },
            })
            .collect()
    }

    fn translate_trigger_expression(expression: &str) -> String {
        let mut value = canonicalize(expression);
        value = rewrite_trigger_null_comparisons(&value);
        value = value.replace("current_timestamp", "datetime('now')");
        normalize_expression(&value)
    }

    fn rewrite_trigger_null_comparisons(expression: &str) -> String {
        let mut output = String::new();
        let mut index = 0;
        while index < expression.len() {
            let prefix = if expression[index..].starts_with("old.") {
                Some("old.")
            } else if expression[index..].starts_with("new.") {
                Some("new.")
            } else {
                None
            };
            let Some(prefix) = prefix else {
                let ch = expression[index..].chars().next().unwrap();
                output.push(ch);
                index += ch.len_utf8();
                continue;
            };
            let column_start = index + prefix.len();
            let mut column_end = column_start;
            while column_end < expression.len() {
                let ch = expression[column_end..].chars().next().unwrap();
                if ch.is_ascii_alphanumeric() || ch == '_' {
                    column_end += ch.len_utf8();
                } else {
                    break;
                }
            }
            let mut operator_start = column_end;
            while operator_start < expression.len()
                && expression[operator_start..].starts_with(char::is_whitespace)
            {
                operator_start += expression[operator_start..]
                    .chars()
                    .next()
                    .unwrap()
                    .len_utf8();
            }
            let (operator, replacement) = if expression[operator_start..].starts_with("is not ") {
                ("is not ", "is distinct from ")
            } else if expression[operator_start..].starts_with("is ") {
                ("is ", "is not distinct from ")
            } else {
                ("", "")
            };
            if operator.is_empty() {
                let ch = expression[index..].chars().next().unwrap();
                output.push(ch);
                index += ch.len_utf8();
                continue;
            }
            let rhs_start = operator_start + operator.len();
            if !(expression[rhs_start..].starts_with("old.")
                || expression[rhs_start..].starts_with("new."))
            {
                let ch = expression[index..].chars().next().unwrap();
                output.push(ch);
                index += ch.len_utf8();
                continue;
            }
            output.push_str(&expression[index..operator_start]);
            output.push_str(replacement);
            index = rhs_start;
        }
        output
    }

    fn parse_function_body(source: &str) -> Result<(Option<String>, Vec<TriggerEffect>), String> {
        let source = canonicalize(source);
        let source = strip_word_prefix(&source, "begin")
            .ok_or_else(|| "trigger function body has no BEGIN".to_owned())?;
        let source = source
            .strip_suffix("end;")
            .or_else(|| source.strip_suffix("end"))
            .ok_or_else(|| "trigger function body has no final END".to_owned())?
            .trim();
        let body = source
            .strip_suffix("return null;")
            .ok_or_else(|| "trigger function body does not return NULL".to_owned())?
            .trim();
        let (condition, body) = if let Some(rest) = strip_word_prefix(body, "if") {
            let then = find_word_at_depth_zero(rest, "then")
                .ok_or_else(|| "trigger function IF has no THEN".to_owned())?;
            let guarded = rest[then + "then".len()..].trim();
            let guarded = guarded
                .strip_suffix("end if;")
                .or_else(|| guarded.strip_suffix("end if"))
                .ok_or_else(|| "trigger function IF has no END IF".to_owned())?
                .trim();
            (Some(rest[..then].trim().to_owned()), guarded)
        } else {
            (None, body)
        };
        let mut effects = Vec::new();
        for statement in split_top_level(body, ';') {
            let statement = statement.trim();
            if statement.is_empty() {
                continue;
            }
            let statement = statement
                .strip_suffix(" on conflict do nothing")
                .unwrap_or(statement)
                .trim();
            effects.push(parse_trigger_statement(statement)?);
        }
        Ok((condition, effects))
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum ExpressionToken {
        Word(String),
        Number(String),
        Literal(String),
        Symbol(String),
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum Expression {
        Atom(String),
        Not(Box<Expression>),
        And(Vec<Expression>),
        Or(Vec<Expression>),
        Binary {
            operator: String,
            left: Box<Expression>,
            right: Box<Expression>,
        },
        IsNull {
            expression: Box<Expression>,
            negated: bool,
        },
        InList {
            expression: Box<Expression>,
            items: Vec<Expression>,
            negated: bool,
        },
        Unary {
            operator: String,
            expression: Box<Expression>,
        },
        Call {
            name: String,
            arguments: Vec<Expression>,
        },
        Array(Vec<Expression>),
        Case {
            branches: Vec<(Expression, Expression)>,
            fallback: Option<Box<Expression>>,
        },
    }

    fn tokenize_expression(expression: &str) -> Option<Vec<ExpressionToken>> {
        let mut tokens = Vec::new();
        let mut index = 0;
        while index < expression.len() {
            let ch = expression[index..].chars().next()?;
            if ch.is_whitespace() {
                index += ch.len_utf8();
                continue;
            }
            let rest = &expression[index..];
            if rest.starts_with("--") {
                while index < expression.len() {
                    let next = expression[index..].chars().next()?;
                    index += next.len_utf8();
                    if next == '\n' {
                        break;
                    }
                }
                continue;
            }
            if rest.starts_with("/*") {
                index += 2;
                let end = expression[index..].find("*/")?;
                index += end + 2;
                continue;
            }
            if ch == '\'' {
                let start = index;
                index += 1;
                loop {
                    let next = expression[index..].chars().next()?;
                    index += next.len_utf8();
                    if next == '\'' {
                        if expression[index..].starts_with('\'') {
                            index += 1;
                            continue;
                        }
                        break;
                    }
                }
                tokens.push(ExpressionToken::Literal(
                    expression[start..index].to_owned(),
                ));
                continue;
            }
            if ch == '"' {
                index += 1;
                let mut identifier = String::new();
                loop {
                    let next = expression[index..].chars().next()?;
                    index += next.len_utf8();
                    if next == '"' {
                        if expression[index..].starts_with('"') {
                            identifier.push('"');
                            index += 1;
                            continue;
                        }
                        break;
                    }
                    identifier.push(next);
                }
                tokens.push(ExpressionToken::Word(identifier.to_ascii_lowercase()));
                continue;
            }
            if ch.is_ascii_digit() {
                let start = index;
                index += 1;
                while let Some(next) = expression[index..].chars().next() {
                    if next.is_ascii_digit() || next == '.' {
                        index += 1;
                    } else {
                        break;
                    }
                }
                tokens.push(ExpressionToken::Number(expression[start..index].to_owned()));
                continue;
            }
            if ch.is_ascii_alphabetic() || ch == '_' {
                let start = index;
                index += 1;
                while let Some(next) = expression[index..].chars().next() {
                    let qualified = next == '.'
                        && expression[index + 1..]
                            .chars()
                            .next()
                            .is_some_and(|after| after.is_ascii_alphabetic() || after == '_');
                    if next.is_ascii_alphanumeric() || next == '_' || next == '$' || qualified {
                        index += 1;
                    } else {
                        break;
                    }
                }
                tokens.push(ExpressionToken::Word(
                    expression[start..index].to_ascii_lowercase(),
                ));
                continue;
            }
            let mut matched = false;
            for (symbol, replacement) in [
                ("!~~*", "not ilike"),
                ("~~*", "ilike"),
                ("!~~", "not like"),
                ("~~", "like"),
            ] {
                if rest.starts_with(symbol) {
                    index += symbol.len();
                    if let Some(word) = replacement.strip_prefix("not ") {
                        tokens.push(ExpressionToken::Word("not".to_owned()));
                        tokens.push(ExpressionToken::Word(word.to_owned()));
                    } else {
                        tokens.push(ExpressionToken::Word(replacement.to_owned()));
                    }
                    matched = true;
                    break;
                }
            }
            if matched {
                continue;
            }
            for (symbol, replacement) in [
                (">=", ">="),
                ("<=", "<="),
                ("<>", "<>"),
                ("!=", "<>"),
                ("!~", "!~"),
                ("||", "||"),
            ] {
                if rest.starts_with(symbol) {
                    index += symbol.len();
                    tokens.push(ExpressionToken::Symbol(replacement.to_owned()));
                    matched = true;
                    break;
                }
            }
            if matched {
                continue;
            }
            if rest.starts_with("->") || rest.starts_with("::") {
                return None;
            }
            if "()[],=<>+-*/%~".contains(ch) {
                tokens.push(ExpressionToken::Symbol(ch.to_string()));
                index += ch.len_utf8();
                continue;
            }
            return None;
        }
        Some(tokens)
    }

    struct ExpressionParser {
        tokens: Vec<ExpressionToken>,
        position: usize,
    }

    impl ExpressionParser {
        fn new(tokens: Vec<ExpressionToken>) -> Self {
            Self {
                tokens,
                position: 0,
            }
        }

        fn peek(&self) -> Option<&ExpressionToken> {
            self.tokens.get(self.position)
        }

        fn at_word(&self, word: &str) -> bool {
            matches!(self.peek(), Some(ExpressionToken::Word(candidate)) if candidate == word)
        }

        fn at_symbol(&self, symbol: &str) -> bool {
            matches!(self.peek(), Some(ExpressionToken::Symbol(candidate)) if candidate == symbol)
        }

        fn take(&mut self) -> Option<ExpressionToken> {
            let token = self.tokens.get(self.position)?.clone();
            self.position += 1;
            Some(token)
        }

        fn parse_complete(mut self) -> Option<Expression> {
            let expression = self.parse_or()?;
            (self.position == self.tokens.len()).then_some(expression)
        }

        fn parse_or(&mut self) -> Option<Expression> {
            let mut items = vec![self.parse_and()?];
            while self.at_word("or") {
                self.position += 1;
                items.push(self.parse_and()?);
            }
            Some(if items.len() == 1 {
                items.pop()?
            } else {
                Expression::Or(items)
            })
        }

        fn parse_and(&mut self) -> Option<Expression> {
            let mut items = vec![self.parse_not()?];
            while self.at_word("and") {
                self.position += 1;
                items.push(self.parse_not()?);
            }
            Some(if items.len() == 1 {
                items.pop()?
            } else {
                Expression::And(items)
            })
        }

        fn parse_not(&mut self) -> Option<Expression> {
            if self.at_word("not") {
                self.position += 1;
                return Some(Expression::Not(Box::new(self.parse_not()?)));
            }
            self.parse_comparison()
        }

        fn comparison_operator(&self) -> Option<String> {
            match self.peek()? {
                ExpressionToken::Symbol(symbol)
                    if matches!(
                        symbol.as_str(),
                        "=" | "<>" | "<" | "<=" | ">" | ">=" | "~" | "!~"
                    ) =>
                {
                    Some(symbol.clone())
                }
                ExpressionToken::Word(word) if matches!(word.as_str(), "like" | "ilike") => {
                    Some(word.clone())
                }
                _ => None,
            }
        }

        fn quantified_membership(
            left: Expression,
            operator: &str,
            right: Expression,
        ) -> Option<Expression> {
            let Expression::Call { name, arguments } = right else {
                return Some(Expression::Binary {
                    operator: operator.to_owned(),
                    left: Box::new(left),
                    right: Box::new(right),
                });
            };
            let negated = match (operator, name.as_str()) {
                ("=", "any") => false,
                ("<>", "all") => true,
                _ => {
                    return Some(Expression::Binary {
                        operator: operator.to_owned(),
                        left: Box::new(left),
                        right: Box::new(Expression::Call { name, arguments }),
                    });
                }
            };
            let [Expression::Array(items)] = arguments.as_slice() else {
                return Some(Expression::Binary {
                    operator: operator.to_owned(),
                    left: Box::new(left),
                    right: Box::new(Expression::Call { name, arguments }),
                });
            };
            if items.len() == 1 {
                return Some(Expression::Binary {
                    operator: if negated { "<>" } else { "=" }.to_owned(),
                    left: Box::new(left),
                    right: Box::new(items[0].clone()),
                });
            }
            Some(Expression::InList {
                expression: Box::new(left),
                items: items.clone(),
                negated,
            })
        }

        fn parse_comparison(&mut self) -> Option<Expression> {
            let mut left = self.parse_addition()?;
            loop {
                if let Some(operator) = self.comparison_operator() {
                    self.position += 1;
                    let right = self.parse_addition()?;
                    left = Self::quantified_membership(left, &operator, right)?;
                    continue;
                }
                if self.at_word("is") {
                    self.position += 1;
                    let negated = self.at_word("not");
                    if negated {
                        self.position += 1;
                    }
                    if self.at_word("null") {
                        self.position += 1;
                        left = Expression::IsNull {
                            expression: Box::new(left),
                            negated,
                        };
                        continue;
                    }
                    if self.at_word("distinct") {
                        self.position += 1;
                        if !self.at_word("from") {
                            return None;
                        }
                        self.position += 1;
                        let right = self.parse_addition()?;
                        left = Expression::Binary {
                            operator: if negated {
                                "is not distinct from".to_owned()
                            } else {
                                "is distinct from".to_owned()
                            },
                            left: Box::new(left),
                            right: Box::new(right),
                        };
                        continue;
                    }
                    return None;
                }
                if self.at_word("between") {
                    self.position += 1;
                    let low = self.parse_addition()?;
                    if !self.at_word("and") {
                        return None;
                    }
                    self.position += 1;
                    let high = self.parse_addition()?;
                    left = Self::between(left, low, high, false);
                    continue;
                }
                if self.at_word("in") {
                    self.position += 1;
                    let items = self.parse_parenthesized_list()?;
                    left = Expression::InList {
                        expression: Box::new(left),
                        items,
                        negated: false,
                    };
                    continue;
                }
                if self.at_word("not")
                    && matches!(
                        self.tokens.get(self.position + 1),
                        Some(ExpressionToken::Word(word))
                            if matches!(word.as_str(), "in" | "like" | "ilike" | "between")
                    )
                {
                    self.position += 1;
                    if self.at_word("in") {
                        self.position += 1;
                        let items = self.parse_parenthesized_list()?;
                        left = Expression::InList {
                            expression: Box::new(left),
                            items,
                            negated: true,
                        };
                        continue;
                    }
                    if self.at_word("like") || self.at_word("ilike") {
                        let operator = if self.at_word("like") {
                            "not like"
                        } else {
                            "not ilike"
                        };
                        self.position += 1;
                        let right = self.parse_addition()?;
                        left = Expression::Binary {
                            operator: operator.to_owned(),
                            left: Box::new(left),
                            right: Box::new(right),
                        };
                        continue;
                    }
                    self.position += 1;
                    let low = self.parse_addition()?;
                    if !self.at_word("and") {
                        return None;
                    }
                    self.position += 1;
                    let high = self.parse_addition()?;
                    left = Self::between(left, low, high, true);
                    continue;
                }
                break;
            }
            Some(left)
        }

        fn between(
            left: Expression,
            low: Expression,
            high: Expression,
            negated: bool,
        ) -> Expression {
            let positive = Expression::And(vec![
                Expression::Binary {
                    operator: ">=".to_owned(),
                    left: Box::new(left.clone()),
                    right: Box::new(low),
                },
                Expression::Binary {
                    operator: "<=".to_owned(),
                    left: Box::new(left),
                    right: Box::new(high),
                },
            ]);
            if negated {
                Expression::Not(Box::new(positive))
            } else {
                positive
            }
        }

        fn parse_addition(&mut self) -> Option<Expression> {
            let mut left = self.parse_multiplication()?;
            loop {
                let operator = match self.peek() {
                    Some(ExpressionToken::Symbol(symbol))
                        if matches!(symbol.as_str(), "+" | "-" | "||") =>
                    {
                        symbol.clone()
                    }
                    _ => break,
                };
                self.position += 1;
                let right = self.parse_multiplication()?;
                left = Expression::Binary {
                    operator,
                    left: Box::new(left),
                    right: Box::new(right),
                };
            }
            Some(left)
        }

        fn parse_multiplication(&mut self) -> Option<Expression> {
            let mut left = self.parse_unary()?;
            loop {
                let operator = match self.peek() {
                    Some(ExpressionToken::Symbol(symbol))
                        if matches!(symbol.as_str(), "*" | "/" | "%") =>
                    {
                        symbol.clone()
                    }
                    _ => break,
                };
                self.position += 1;
                let right = self.parse_unary()?;
                left = Expression::Binary {
                    operator,
                    left: Box::new(left),
                    right: Box::new(right),
                };
            }
            Some(left)
        }

        fn parse_unary(&mut self) -> Option<Expression> {
            if let Some(ExpressionToken::Symbol(operator)) = self.peek()
                && matches!(operator.as_str(), "-" | "+")
            {
                let operator = operator.clone();
                self.position += 1;
                return Some(Expression::Unary {
                    operator,
                    expression: Box::new(self.parse_unary()?),
                });
            }
            self.parse_primary()
        }

        fn parse_parenthesized_list(&mut self) -> Option<Vec<Expression>> {
            if !self.at_symbol("(") {
                return None;
            }
            self.position += 1;
            let mut items = Vec::new();
            if self.at_symbol(")") {
                self.position += 1;
                return Some(items);
            }
            items.push(self.parse_or()?);
            while self.at_symbol(",") {
                self.position += 1;
                items.push(self.parse_or()?);
            }
            if !self.at_symbol(")") {
                return None;
            }
            self.position += 1;
            Some(items)
        }

        fn parse_case(&mut self) -> Option<Expression> {
            let mut branches = Vec::new();
            while self.at_word("when") {
                self.position += 1;
                let condition = self.parse_or()?;
                if !self.at_word("then") {
                    return None;
                }
                self.position += 1;
                let value = self.parse_or()?;
                branches.push((condition, value));
            }
            let fallback = if self.at_word("else") {
                self.position += 1;
                Some(Box::new(self.parse_or()?))
            } else {
                None
            };
            if !self.at_word("end") {
                return None;
            }
            self.position += 1;
            Some(Expression::Case { branches, fallback })
        }

        fn parse_primary(&mut self) -> Option<Expression> {
            let token = self.take()?;
            match token {
                ExpressionToken::Literal(value) | ExpressionToken::Number(value) => {
                    Some(Expression::Atom(value))
                }
                ExpressionToken::Symbol(symbol) if symbol == "(" => {
                    let expression = self.parse_or()?;
                    if !self.at_symbol(")") {
                        return None;
                    }
                    self.position += 1;
                    Some(expression)
                }
                ExpressionToken::Word(word) => {
                    if word == "case" {
                        return self.parse_case();
                    }
                    if word == "exists" {
                        return None;
                    }
                    if word == "array" && self.at_symbol("[") {
                        self.position += 1;
                        let mut items = Vec::new();
                        if !self.at_symbol("]") {
                            items.push(self.parse_or()?);
                            while self.at_symbol(",") {
                                self.position += 1;
                                items.push(self.parse_or()?);
                            }
                        }
                        if !self.at_symbol("]") {
                            return None;
                        }
                        self.position += 1;
                        return Some(Expression::Array(items));
                    }
                    if self.at_symbol("(") {
                        let arguments = self.parse_parenthesized_list()?;
                        return Some(Expression::Call {
                            name: word,
                            arguments,
                        });
                    }
                    Some(Expression::Atom(word))
                }
                _ => None,
            }
        }
    }

    fn expression_precedence(expression: &Expression) -> u8 {
        match expression {
            Expression::Or(_) => 1,
            Expression::And(_) => 2,
            Expression::Not(_) => 3,
            Expression::IsNull { .. } | Expression::InList { .. } => 4,
            Expression::Binary { operator, .. } => match operator.as_str() {
                "="
                | "<>"
                | "<"
                | "<="
                | ">"
                | ">="
                | "~"
                | "!~"
                | "like"
                | "ilike"
                | "not like"
                | "not ilike"
                | "is distinct from"
                | "is not distinct from" => 4,
                "+" | "-" | "||" => 5,
                _ => 6,
            },
            Expression::Unary { .. } => 7,
            Expression::Atom(_)
            | Expression::Call { .. }
            | Expression::Array(_)
            | Expression::Case { .. } => 8,
        }
    }

    fn render_expression(expression: &Expression, minimum: u8) -> String {
        let precedence = expression_precedence(expression);
        let rendered = match expression {
            Expression::Atom(value) => value.clone(),
            Expression::Not(inner) => format!("not {}", render_expression(inner, 4)),
            Expression::Or(items) => items
                .iter()
                .map(|item| render_expression(item, 2))
                .collect::<Vec<_>>()
                .join(" or "),
            Expression::And(items) => {
                let mut parts = Vec::new();
                for item in items {
                    if let Expression::And(nested) = item {
                        for inner in nested {
                            parts.push(render_expression(inner, 3));
                        }
                    } else {
                        parts.push(render_expression(item, 3));
                    }
                }
                parts.join(" and ")
            }
            Expression::IsNull {
                expression,
                negated,
            } => format!(
                "{} {}",
                render_expression(expression, 5),
                if *negated { "is not null" } else { "is null" }
            ),
            Expression::InList {
                expression,
                items,
                negated,
            } => {
                let left = render_expression(expression, 5);
                if items.len() == 1 {
                    format!(
                        "{left} {} {}",
                        if *negated { "<>" } else { "=" },
                        render_expression(&items[0], 5)
                    )
                } else {
                    let list = items
                        .iter()
                        .map(|item| render_expression(item, 0))
                        .collect::<Vec<_>>()
                        .join(",");
                    format!("{left} {}in({list})", if *negated { "not " } else { "" })
                }
            }
            Expression::Binary {
                operator,
                left,
                right,
            } => {
                let rendered_left = render_expression(left, precedence);
                let right_minimum = if matches!(operator.as_str(), "-" | "/") {
                    precedence + 1
                } else {
                    precedence
                };
                let rendered_right = render_expression(right, right_minimum);
                format!("{rendered_left} {operator} {rendered_right}")
            }
            Expression::Unary {
                operator,
                expression,
            } => format!("{operator}{}", render_expression(expression, 7)),
            Expression::Call { name, arguments } => {
                let list = arguments
                    .iter()
                    .map(|argument| render_expression(argument, 0))
                    .collect::<Vec<_>>()
                    .join(",");
                format!("{name}({list})")
            }
            Expression::Array(items) => {
                let list = items
                    .iter()
                    .map(|item| render_expression(item, 0))
                    .collect::<Vec<_>>()
                    .join(",");
                format!("array[{list}]")
            }
            Expression::Case { branches, fallback } => {
                let mut parts = vec!["case".to_owned()];
                for (condition, value) in branches {
                    parts.push(format!(
                        "when {} then {}",
                        render_expression(condition, 0),
                        render_expression(value, 0)
                    ));
                }
                if let Some(fallback) = fallback {
                    parts.push(format!("else {}", render_expression(fallback, 0)));
                }
                parts.push("end".to_owned());
                parts.join(" ")
            }
        };
        if precedence < minimum {
            format!("({rendered})")
        } else {
            rendered
        }
    }

    fn normalize_expression(expression: &str) -> String {
        let expression = unquote_identifiers(&canonicalize(expression));
        let expression = strip_postgres_casts(&expression);
        let fallback = || {
            let expression = expression
                .replace("= any(array[false,true])", "in(false,true)")
                .replace("= any(array[true,false])", "in(false,true)");
            normalize_parentheses(&expression)
        };
        if let Some(tokens) = tokenize_expression(&expression) {
            if tokens
                .iter()
                .any(|token| matches!(token, ExpressionToken::Word(word) if word == "select"))
            {
                return fallback();
            }
            if let Some(parsed) = ExpressionParser::new(tokens).parse_complete() {
                return render_expression(&parsed, 0);
            }
        }
        fallback()
    }

    fn unquote_identifiers(expression: &str) -> String {
        let mut output = String::new();
        let mut index = 0;
        while index < expression.len() {
            if expression[index..].starts_with('"') {
                let start = index + 1;
                let mut end = start;
                let mut identifier = String::new();
                while end < expression.len() {
                    let ch = expression[end..].chars().next().unwrap();
                    if ch == '"' {
                        if expression[end + 1..].starts_with('"') {
                            identifier.push('"');
                            end += 2;
                            continue;
                        }
                        break;
                    }
                    identifier.push(ch);
                    end += ch.len_utf8();
                }
                let simple = !identifier.is_empty()
                    && identifier.chars().all(|ch| {
                        ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_' || ch == '$'
                    })
                    && identifier
                        .chars()
                        .next()
                        .is_some_and(|ch| ch.is_ascii_lowercase() || ch == '_');
                if end < expression.len() && simple {
                    output.push_str(&identifier);
                    index = end + 1;
                    continue;
                }
            }
            let ch = expression[index..].chars().next().unwrap();
            output.push(ch);
            index += ch.len_utf8();
        }
        output
    }

    fn strip_postgres_casts(expression: &str) -> String {
        const TYPES: [&str; 14] = [
            "timestamp without time zone",
            "timestamp with time zone",
            "character varying",
            "double precision",
            "smallint",
            "integer",
            "bigint",
            "boolean",
            "numeric",
            "varchar",
            "text",
            "real",
            "bytea",
            "jsonb",
        ];
        let mut output = String::new();
        let mut index = 0;
        let mut in_string = false;
        while index < expression.len() {
            let ch = expression[index..].chars().next().unwrap();
            if ch == '\'' {
                output.push(ch);
                index += ch.len_utf8();
                if in_string && expression[index..].starts_with('\'') {
                    output.push('\'');
                    index += 1;
                    continue;
                }
                in_string = !in_string;
                continue;
            }
            if !in_string && expression[index..].starts_with("::") {
                let rest = &expression[index + 2..];
                if let Some(ty) = TYPES.iter().find(|ty| {
                    rest.starts_with(*ty)
                        && rest[ty.len()..]
                            .chars()
                            .next()
                            .is_none_or(|ch| !(ch.is_ascii_alphanumeric() || ch == '_'))
                }) {
                    index += 2 + ty.len();
                    continue;
                }
            }
            output.push(ch);
            index += ch.len_utf8();
        }
        output
    }

    fn normalize_parentheses(expression: &str) -> String {
        let mut output = String::new();
        let mut index = 0;
        while index < expression.len() {
            let ch = expression[index..].chars().next().unwrap();
            if ch != '(' {
                output.push(ch);
                index += ch.len_utf8();
                continue;
            }
            let Some(close) = matching_paren(expression, index) else {
                output.push(ch);
                index += ch.len_utf8();
                continue;
            };
            let inner = normalize_parentheses(&expression[index + 1..close]);
            let previous_word = expression[..index]
                .trim_end()
                .split(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_'))
                .next_back()
                .unwrap_or("");
            let is_keyword = matches!(
                previous_word,
                "and"
                    | "or"
                    | "not"
                    | "is"
                    | "in"
                    | "any"
                    | "all"
                    | "when"
                    | "then"
                    | "else"
                    | "where"
                    | "select"
            );
            let call_or_list = previous_word == "in"
                || previous_word == "any"
                || previous_word == "all"
                || (!previous_word.is_empty() && !is_keyword);
            let grouped_boolean = find_word_at_depth_zero(&inner, "and").is_some()
                || find_word_at_depth_zero(&inner, "or").is_some();
            let grouped_arithmetic = find_char_at_depth_zero(&inner, '+').is_some()
                || find_char_at_depth_zero(&inner, '*').is_some()
                || find_char_at_depth_zero(&inner, '/').is_some()
                || find_char_at_depth_zero(&inner, '%').is_some();
            if call_or_list || grouped_boolean || grouped_arithmetic {
                output.push('(');
                output.push_str(&inner);
                output.push(')');
            } else {
                if output
                    .chars()
                    .next_back()
                    .is_some_and(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == ')')
                    && inner
                        .chars()
                        .next()
                        .is_some_and(|ch| ch.is_ascii_alphanumeric() || ch == '_')
                {
                    output.push(' ');
                }
                output.push_str(&inner);
            }
            index = close + 1;
        }
        output
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::DatabaseConfig;

    async fn migrated_database() -> Database {
        let database = Database::open(DatabaseConfig::default())
            .await
            .expect("in-memory database opens");
        MigrationRunner::new(&database)
            .run()
            .await
            .expect("migrations apply");
        database
    }

    #[test]
    fn migration_inventory_keeps_v89_head_and_checksums() {
        assert_eq!(MigrationRunner::migrations().len(), 89);
        assert_eq!(
            MigrationRunner::migrations()
                .last()
                .expect("last migration")
                .version,
            89
        );
        MigrationRunner::validate_embedded_checksums().expect("checksums unchanged");
        let manifest = SchemaManifest::embedded().expect("embedded manifest parses");
        assert_eq!(manifest.schema_version, 89);
        assert_eq!(manifest.tables.len(), 90);
        assert_eq!(
            manifest
                .tables
                .iter()
                .filter(|table| table.scope == BackendScope::Shared)
                .count(),
            83
        );
        assert_eq!(
            manifest
                .tables
                .iter()
                .filter(|table| table.scope == BackendScope::PostgreSql)
                .count(),
            7
        );
        assert_eq!(manifest.triggers.len(), 42);
    }

    #[cfg(feature = "postgres")]
    #[test]
    fn postgres_migration_inventory_has_v90_head() {
        assert_eq!(
            postgres::postgres_migrations_head().expect("PostgreSQL migration head"),
            90
        );
    }

    #[tokio::test(flavor = "current_thread")]
    async fn embedded_manifest_validates_against_live_v89_schema() {
        let database = migrated_database().await;
        let report = validate_live_schema(&database)
            .await
            .expect("manifest validates against live schema");
        assert_eq!(report.schema_version, 89);
        assert_eq!(report.tables, 83);
    }

    #[tokio::test(flavor = "current_thread")]
    #[ignore = "regenerates the committed logical schema manifest asset"]
    async fn regenerate_schema_manifest_asset() {
        let database = migrated_database().await;
        let raw = introspect_raw(&database).await.expect("schema introspects");
        let manifest =
            manifest_from_raw(&raw, raw.applied_schema_version).expect("manifest builds");
        assert_eq!(manifest.schema_version, 89);
        let json = serde_json::to_string_pretty(&manifest).expect("manifest serializes");
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/assets/db/schema_manifest.json"
        );
        std::fs::write(path, format!("{json}\n")).expect("manifest asset writes");
    }
}
