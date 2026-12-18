//! The logical schema authority and its live-SQLite validator.
//!
//! The manifest is a backend-neutral description of the v87 logical schema.
//! SQLite is the only live backend in this milestone; the validator compares
//! the manifest to SQLite's introspected tables, columns, constraints, indexes,
//! foreign keys, and observable trigger effects. No migration is created here.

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
}

/// Validate the committed manifest, migration checksums, and the live v87
/// SQLite schema against each other.
pub async fn validate_live_schema(
    database: &Database,
) -> Result<SchemaManifestReport, SchemaManifestError> {
    MigrationRunner::validate_embedded_checksums()
        .map_err(|error| SchemaManifestError::Migration(error.to_string()))?;
    let manifest = SchemaManifest::embedded()?;
    manifest.validate_against_database(database).await
}

fn migrations_head() -> Result<i64, SchemaManifestError> {
    let migrations = MigrationRunner::migrations();
    let head = migrations
        .last()
        .map(|migration| i64::from(migration.version))
        .unwrap_or(0);
    if migrations.len() != 87 || head != 87 {
        return Err(SchemaManifestError::Migration(format!(
            "expected 87 migrations with head 87, found {} with head {head}",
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
        .filter(|table| table.scope != BackendScope::PostgreSql)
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
        .filter(|trigger| trigger.scope != BackendScope::PostgreSql)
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
    if value == "current_timestamp" {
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
    fn migration_inventory_keeps_v87_head_and_checksums() {
        assert_eq!(MigrationRunner::migrations().len(), 87);
        assert_eq!(
            MigrationRunner::migrations()
                .last()
                .expect("last migration")
                .version,
            87
        );
        MigrationRunner::validate_embedded_checksums().expect("checksums unchanged");
        let manifest = SchemaManifest::embedded().expect("embedded manifest parses");
        assert_eq!(manifest.schema_version, 87);
        assert_eq!(manifest.tables.len(), 83);
        assert_eq!(manifest.triggers.len(), 42);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn embedded_manifest_validates_against_live_v87_schema() {
        let database = migrated_database().await;
        let report = validate_live_schema(&database)
            .await
            .expect("manifest validates against live schema");
        assert_eq!(report.schema_version, 87);
        assert_eq!(report.tables, 83);
    }

    #[tokio::test(flavor = "current_thread")]
    #[ignore = "regenerates the committed logical schema manifest asset"]
    async fn regenerate_schema_manifest_asset() {
        let database = migrated_database().await;
        let raw = introspect_raw(&database).await.expect("schema introspects");
        let manifest =
            manifest_from_raw(&raw, raw.applied_schema_version).expect("manifest builds");
        assert_eq!(manifest.schema_version, 87);
        let json = serde_json::to_string_pretty(&manifest).expect("manifest serializes");
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/assets/db/schema_manifest.json"
        );
        std::fs::write(path, format!("{json}\n")).expect("manifest asset writes");
    }
}
