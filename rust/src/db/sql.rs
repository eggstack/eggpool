//! Backend-neutral SQL execution facade.
//!
//! Domain repositories keep one SQL dialect: SQLite's `?1`/`?` placeholders and
//! rusqlite-shaped statement, row, and parameter access. The adapter below owns
//! the backend difference. SQLite executes the statement unchanged through the
//! single serialized worker. PostgreSQL executes the same logical statement
//! with positional `$N` placeholders through a leased client and decodes rows
//! from the server's column types.
//!
//! This is not a SQL transpiler. The only statement-level adaptations are the
//! placeholder numbering and one documented namespace qualification
//! (`json_object` exists in `pg_catalog` and would otherwise shadow the
//! baseline's compatibility function). Everything else is either shared SQL or
//! a narrow dialect primitive owned by the adapter.

use std::fmt;
use std::marker::PhantomData;

#[cfg(feature = "postgres")]
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};
#[cfg(feature = "postgres")]
use std::{
    pin::Pin,
    sync::Arc,
    task::{Context, Poll, Wake, Waker},
    thread::{self, Thread},
    time::Duration,
};

use thiserror::Error;
use tokio_rusqlite::rusqlite;

/// One SQL value in the backend-neutral vocabulary.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Integer(i64),
    Real(f64),
    Text(String),
    Blob(Vec<u8>),
    Boolean(bool),
}

impl Value {
    /// The neutral type name used in column-type diagnostics.
    pub const fn type_name(&self) -> Type {
        match self {
            Self::Null => Type::Null,
            Self::Integer(_) => Type::Integer,
            Self::Real(_) => Type::Real,
            Self::Text(_) => Type::Text,
            Self::Blob(_) => Type::Blob,
            Self::Boolean(_) => Type::Boolean,
        }
    }

    fn to_sqlite(&self) -> rusqlite::types::Value {
        match self {
            Self::Null => rusqlite::types::Value::Null,
            Self::Integer(value) => rusqlite::types::Value::Integer(*value),
            Self::Real(value) => rusqlite::types::Value::Real(*value),
            Self::Text(value) => rusqlite::types::Value::Text(value.clone()),
            Self::Blob(value) => rusqlite::types::Value::Blob(value.clone()),
            Self::Boolean(value) => rusqlite::types::Value::Integer(i64::from(*value)),
        }
    }
}

/// The neutral column type reported in a type-mismatch error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Type {
    Null,
    Integer,
    Real,
    Text,
    Blob,
    Boolean,
}

impl fmt::Display for Type {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Null => "NULL",
            Self::Integer => "INTEGER",
            Self::Real => "REAL",
            Self::Text => "TEXT",
            Self::Blob => "BLOB",
            Self::Boolean => "BOOLEAN",
        })
    }
}

/// The neutral SQL failure taxonomy.
///
/// Domain modules match these categories. The SQLite and PostgreSQL adapters
/// translate driver failures into them; driver text, parameters, and
/// connection strings never cross this boundary.
#[derive(Debug, Error)]
pub enum Error {
    #[error("query returned no rows")]
    QueryReturnedNoRows,
    #[error("invalid query")]
    InvalidQuery,
    #[error("invalid parameter name: {0}")]
    InvalidParameterName(String),
    #[error("invalid column type at index {0} ({1}): expected {2}")]
    InvalidColumnType(usize, String, Type),
    #[error("parameter conversion failed: {0}")]
    ToSqlConversionFailure(Box<dyn std::error::Error + Send + Sync>),
    #[error("invalid parameter count: expected {expected}, got {actual}")]
    InvalidParameterCount { expected: usize, actual: usize },
    #[error("constraint violation during {operation}: {detail}")]
    Constraint {
        operation: String,
        detail: String,
        conflict: bool,
    },
    #[error("backend busy during {operation}: {detail}")]
    Busy { operation: String, detail: String },
    #[error("backend serialization failure during {operation}: {detail}")]
    Serialization { operation: String, detail: String },
    #[error("backend is read-only")]
    ReadOnly,
    #[error("backend connection is closed")]
    Closed,
    #[error("backend unavailable: {detail}")]
    Unavailable { detail: String },
    #[error("backend failure: {detail}")]
    Backend { detail: String },
    #[error("operation contract rejected for {operation}: {reason}")]
    OperationContract {
        operation: String,
        reason: &'static str,
    },
}

impl Error {
    /// Whether this error is a unique/primary-key conflict.
    pub const fn is_conflict(&self) -> bool {
        matches!(self, Self::Constraint { conflict: true, .. })
    }
}

/// The backend-neutral result alias.
pub type Result<T> = std::result::Result<T, Error>;

impl From<rusqlite::Error> for Error {
    fn from(error: rusqlite::Error) -> Self {
        map_sqlite_error(error)
    }
}

fn map_sqlite_error(error: rusqlite::Error) -> Error {
    match error {
        rusqlite::Error::QueryReturnedNoRows => Error::QueryReturnedNoRows,
        rusqlite::Error::InvalidQuery => Error::InvalidQuery,
        rusqlite::Error::InvalidParameterName(name) => Error::InvalidParameterName(name),
        rusqlite::Error::InvalidColumnType(index, name, kind) => Error::InvalidColumnType(
            index,
            name,
            match kind {
                rusqlite::types::Type::Null => Type::Null,
                rusqlite::types::Type::Integer => Type::Integer,
                rusqlite::types::Type::Real => Type::Real,
                rusqlite::types::Type::Text => Type::Text,
                rusqlite::types::Type::Blob => Type::Blob,
            },
        ),
        rusqlite::Error::ToSqlConversionFailure(source) => Error::ToSqlConversionFailure(source),
        rusqlite::Error::SqliteFailure(failure, message) => {
            use rusqlite::ffi::{
                ErrorCode, SQLITE_CONSTRAINT_CHECK, SQLITE_CONSTRAINT_FOREIGNKEY,
                SQLITE_CONSTRAINT_NOTNULL, SQLITE_CONSTRAINT_PRIMARYKEY, SQLITE_CONSTRAINT_UNIQUE,
            };
            let detail = message.unwrap_or_else(|| failure.to_string());
            match failure.code {
                ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked => Error::Busy {
                    operation: "sqlite".to_owned(),
                    detail,
                },
                ErrorCode::ReadOnly => Error::ReadOnly,
                ErrorCode::ConstraintViolation => Error::Constraint {
                    operation: "sqlite".to_owned(),
                    detail,
                    conflict: matches!(
                        failure.extended_code,
                        SQLITE_CONSTRAINT_UNIQUE | SQLITE_CONSTRAINT_PRIMARYKEY
                    ) && !matches!(
                        failure.extended_code,
                        SQLITE_CONSTRAINT_CHECK
                            | SQLITE_CONSTRAINT_FOREIGNKEY
                            | SQLITE_CONSTRAINT_NOTNULL
                    ),
                },
                _ => Error::Backend { detail },
            }
        }
        other => Error::Backend {
            detail: other.to_string(),
        },
    }
}

/// The parameter-binding surface shared by SQLite and PostgreSQL.
pub trait ToSql {
    fn to_value(&self) -> Value;
}

impl<T: ToSql + ?Sized> ToSql for &T {
    fn to_value(&self) -> Value {
        (*self).to_value()
    }
}

impl ToSql for Box<dyn ToSql> {
    fn to_value(&self) -> Value {
        (**self).to_value()
    }
}

impl ToSql for Value {
    fn to_value(&self) -> Value {
        self.clone()
    }
}

impl ToSql for i64 {
    fn to_value(&self) -> Value {
        Value::Integer(*self)
    }
}

impl ToSql for i32 {
    fn to_value(&self) -> Value {
        Value::Integer(i64::from(*self))
    }
}

impl ToSql for i16 {
    fn to_value(&self) -> Value {
        Value::Integer(i64::from(*self))
    }
}

impl ToSql for i8 {
    fn to_value(&self) -> Value {
        Value::Integer(i64::from(*self))
    }
}

impl ToSql for u32 {
    fn to_value(&self) -> Value {
        Value::Integer(i64::from(*self))
    }
}

impl ToSql for u16 {
    fn to_value(&self) -> Value {
        Value::Integer(i64::from(*self))
    }
}

impl ToSql for u8 {
    fn to_value(&self) -> Value {
        Value::Integer(i64::from(*self))
    }
}

impl ToSql for usize {
    fn to_value(&self) -> Value {
        Value::Integer(i64::try_from(*self).unwrap_or(i64::MAX))
    }
}

impl ToSql for f64 {
    fn to_value(&self) -> Value {
        Value::Real(*self)
    }
}

impl ToSql for f32 {
    fn to_value(&self) -> Value {
        Value::Real(f64::from(*self))
    }
}

impl ToSql for bool {
    fn to_value(&self) -> Value {
        Value::Boolean(*self)
    }
}

impl ToSql for str {
    fn to_value(&self) -> Value {
        Value::Text(self.to_owned())
    }
}

impl ToSql for String {
    fn to_value(&self) -> Value {
        Value::Text(self.clone())
    }
}

impl ToSql for [u8] {
    fn to_value(&self) -> Value {
        Value::Blob(self.to_vec())
    }
}

impl ToSql for Vec<u8> {
    fn to_value(&self) -> Value {
        Value::Blob(self.clone())
    }
}

impl ToSql for serde_json::Value {
    fn to_value(&self) -> Value {
        Value::Text(self.to_string())
    }
}

impl<T: ToSql> ToSql for Option<T> {
    fn to_value(&self) -> Value {
        match self {
            Some(value) => value.to_value(),
            None => Value::Null,
        }
    }
}

/// One parameter list, already converted to neutral values.
#[derive(Debug, Clone, Default)]
pub struct ParamsValues(pub Vec<Value>);

impl ParamsValues {
    fn from_iter<I: IntoIterator<Item = V>, V: ToSql>(iter: I) -> Self {
        Self(iter.into_iter().map(|value| value.to_value()).collect())
    }
}

/// The parameter-list surface.
pub trait Params {
    fn to_values(&self) -> Vec<Value>;
}

impl Params for ParamsValues {
    fn to_values(&self) -> Vec<Value> {
        self.0.clone()
    }
}

impl Params for () {
    fn to_values(&self) -> Vec<Value> {
        Vec::new()
    }
}

impl<T: ToSql, const N: usize> Params for [T; N] {
    fn to_values(&self) -> Vec<Value> {
        self.iter().map(ToSql::to_value).collect()
    }
}

impl<T: ToSql, const N: usize> Params for &[T; N] {
    fn to_values(&self) -> Vec<Value> {
        self.iter().map(ToSql::to_value).collect()
    }
}

impl<T: ToSql> Params for Vec<T> {
    fn to_values(&self) -> Vec<Value> {
        self.iter().map(ToSql::to_value).collect()
    }
}

impl<T: ToSql> Params for &Vec<T> {
    fn to_values(&self) -> Vec<Value> {
        self.iter().map(ToSql::to_value).collect()
    }
}

impl<T: ToSql> Params for &[T] {
    fn to_values(&self) -> Vec<Value> {
        self.iter().map(ToSql::to_value).collect()
    }
}

macro_rules! tuple_params {
    ($(($name:ident, $index:tt)),+ $(,)?) => {
        impl<$($name: ToSql),+> Params for ($($name,)+) {
            fn to_values(&self) -> Vec<Value> {
                vec![$(self.$index.to_value()),+]
            }
        }
    };
}

tuple_params!((A, 0));
tuple_params!((A, 0), (B, 1));
tuple_params!((A, 0), (B, 1), (C, 2));
tuple_params!((A, 0), (B, 1), (C, 2), (D, 3));
tuple_params!((A, 0), (B, 1), (C, 2), (D, 3), (E, 4));
tuple_params!((A, 0), (B, 1), (C, 2), (D, 3), (E, 4), (F, 5));
tuple_params!((A, 0), (B, 1), (C, 2), (D, 3), (E, 4), (F, 5), (G, 6));
tuple_params!(
    (A, 0),
    (B, 1),
    (C, 2),
    (D, 3),
    (E, 4),
    (F, 5),
    (G, 6),
    (H, 7)
);
tuple_params!(
    (A, 0),
    (B, 1),
    (C, 2),
    (D, 3),
    (E, 4),
    (F, 5),
    (G, 6),
    (H, 7),
    (I, 8)
);
tuple_params!(
    (A, 0),
    (B, 1),
    (C, 2),
    (D, 3),
    (E, 4),
    (F, 5),
    (G, 6),
    (H, 7),
    (I, 8),
    (J, 9)
);
tuple_params!(
    (A, 0),
    (B, 1),
    (C, 2),
    (D, 3),
    (E, 4),
    (F, 5),
    (G, 6),
    (H, 7),
    (I, 8),
    (J, 9),
    (K, 10)
);
tuple_params!(
    (A, 0),
    (B, 1),
    (C, 2),
    (D, 3),
    (E, 4),
    (F, 5),
    (G, 6),
    (H, 7),
    (I, 8),
    (J, 9),
    (K, 10),
    (L, 11)
);

/// Build a parameter list from a list of expressions.
#[macro_export]
macro_rules! params {
    () => {
        $crate::db::sql::ParamsValues(Vec::new())
    };
    ($($value:expr),+ $(,)?) => {
        $crate::db::sql::ParamsValues(vec![$($crate::db::sql::ToSql::to_value(&$value)),+])
    };
}

pub use crate::params;

/// Build a parameter list from an iterator of already-typed values.
pub fn params_from_iter<I>(iter: I) -> ParamsValues
where
    I: IntoIterator,
    I::Item: ToSql,
{
    ParamsValues::from_iter(iter)
}

/// ```ignore
/// `optional()``` turns a not-found result into `Ok(None)`.
pub trait OptionalExtension<T> {
    fn optional(self) -> Result<Option<T>>;
}

impl<T> OptionalExtension<T> for Result<T> {
    fn optional(self) -> Result<Option<T>> {
        match self {
            Ok(value) => Ok(Some(value)),
            Err(Error::QueryReturnedNoRows) => Ok(None),
            Err(error) => Err(error),
        }
    }
}

/// A column lookup: an index or a column name.
pub trait RowIndex {
    fn resolve(&self, columns: &[String]) -> Option<usize>;
}

impl RowIndex for usize {
    fn resolve(&self, columns: &[String]) -> Option<usize> {
        (*self < columns.len()).then_some(*self)
    }
}

impl RowIndex for &str {
    fn resolve(&self, columns: &[String]) -> Option<usize> {
        columns.iter().position(|name| name == self)
    }
}

/// A value decoded from a row column.
pub trait FromSql: Sized {
    fn from_sql(index: usize, name: &str, value: &Value) -> Result<Self>;
}

fn invalid_column(index: usize, name: &str, value: &Value) -> Error {
    Error::InvalidColumnType(index, name.to_owned(), value.type_name())
}

fn parse_error(index: usize, name: &str, value: &Value) -> Error {
    Error::ToSqlConversionFailure(Box::new(std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        format!(
            "column {index} ({name}) of type {} could not be decoded",
            value.type_name()
        ),
    )))
}

impl FromSql for i64 {
    fn from_sql(index: usize, name: &str, value: &Value) -> Result<Self> {
        match value {
            Value::Integer(value) => Ok(*value),
            Value::Boolean(value) => Ok(i64::from(*value)),
            Value::Real(value) if value.fract() == 0.0 => Ok(*value as i64),
            Value::Text(value) => value.parse().map_err(|_| {
                Error::ToSqlConversionFailure(Box::new(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("column {index} ({name}) is not an integer"),
                )))
            }),
            other => Err(invalid_column(index, name, other)),
        }
    }
}

impl FromSql for i32 {
    fn from_sql(index: usize, name: &str, value: &Value) -> Result<Self> {
        i32::try_from(i64::from_sql(index, name, value)?).map_err(|_| {
            Error::ToSqlConversionFailure(Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("column {index} ({name}) is out of range for i32"),
            )))
        })
    }
}

impl FromSql for u32 {
    fn from_sql(index: usize, name: &str, value: &Value) -> Result<Self> {
        u32::try_from(i64::from_sql(index, name, value)?).map_err(|_| {
            Error::ToSqlConversionFailure(Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("column {index} ({name}) is out of range for u32"),
            )))
        })
    }
}

impl FromSql for usize {
    fn from_sql(index: usize, name: &str, value: &Value) -> Result<Self> {
        usize::try_from(i64::from_sql(index, name, value)?).map_err(|_| {
            Error::ToSqlConversionFailure(Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("column {index} ({name}) is out of range for usize"),
            )))
        })
    }
}

impl FromSql for f64 {
    fn from_sql(index: usize, name: &str, value: &Value) -> Result<Self> {
        match value {
            Value::Real(value) => Ok(*value),
            Value::Integer(value) => Ok(*value as f64),
            Value::Boolean(value) => Ok(if *value { 1.0 } else { 0.0 }),
            Value::Text(value) => value.parse().map_err(|_| {
                Error::ToSqlConversionFailure(Box::new(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("column {index} ({name}) is not a number"),
                )))
            }),
            other => Err(invalid_column(index, name, other)),
        }
    }
}

impl FromSql for f32 {
    fn from_sql(index: usize, name: &str, value: &Value) -> Result<Self> {
        Ok(f64::from_sql(index, name, value)? as f32)
    }
}

impl FromSql for bool {
    fn from_sql(index: usize, name: &str, value: &Value) -> Result<Self> {
        match value {
            Value::Boolean(value) => Ok(*value),
            Value::Integer(value) => Ok(*value != 0),
            Value::Real(value) => Ok(*value != 0.0),
            Value::Text(value) if value == "1" || value.eq_ignore_ascii_case("true") => Ok(true),
            Value::Text(value) if value == "0" || value.eq_ignore_ascii_case("false") => Ok(false),
            other => Err(invalid_column(index, name, other)),
        }
    }
}

impl FromSql for String {
    fn from_sql(index: usize, name: &str, value: &Value) -> Result<Self> {
        match value {
            Value::Text(value) => Ok(value.clone()),
            other => Err(invalid_column(index, name, other)),
        }
    }
}

impl FromSql for Vec<u8> {
    fn from_sql(index: usize, name: &str, value: &Value) -> Result<Self> {
        match value {
            Value::Blob(value) => Ok(value.clone()),
            other => Err(invalid_column(index, name, other)),
        }
    }
}

impl FromSql for serde_json::Value {
    fn from_sql(index: usize, name: &str, value: &Value) -> Result<Self> {
        match value {
            Value::Null => Ok(serde_json::Value::Null),
            Value::Text(text) => {
                serde_json::from_str(text).map_err(|_| parse_error(index, name, value))
            }
            other => Err(invalid_column(index, name, other)),
        }
    }
}

impl<T: FromSql> FromSql for Option<T> {
    fn from_sql(index: usize, name: &str, value: &Value) -> Result<Self> {
        match value {
            Value::Null => Ok(None),
            other => T::from_sql(index, name, other).map(Some),
        }
    }
}

/// One decoded row with its column names.
pub struct Row<'a> {
    names: Vec<String>,
    values: Vec<Value>,
    _marker: PhantomData<&'a ()>,
}

impl Row<'static> {
    fn owned(names: Vec<String>, values: Vec<Value>) -> Self {
        Self {
            names,
            values,
            _marker: PhantomData,
        }
    }
}

impl Row<'_> {
    pub fn get<I: RowIndex, T: FromSql>(&self, index: I) -> Result<T> {
        let Some(position) = index.resolve(&self.names) else {
            return Err(Error::InvalidQuery);
        };
        let value = self.values.get(position).ok_or(Error::InvalidQuery)?;
        T::from_sql(position, &self.names[position], value)
    }
}

/// The rows a `query_map` call produced, lazily mapped.
pub struct MappedRows<F> {
    rows: std::vec::IntoIter<Row<'static>>,
    mapper: F,
}

impl<F, T> Iterator for MappedRows<F>
where
    F: FnMut(&Row<'_>) -> Result<T>,
{
    type Item = Result<T>;

    fn next(&mut self) -> Option<Self::Item> {
        let row = self.rows.next()?;
        Some((self.mapper)(&row))
    }
}

fn sqlite_values(values: &[Value]) -> Vec<rusqlite::types::Value> {
    values.iter().map(Value::to_sqlite).collect()
}

fn sqlite_row(row: &rusqlite::Row<'_>, names: &[String]) -> Result<Row<'static>> {
    let mut values = Vec::with_capacity(names.len());
    for index in 0..names.len() {
        let value = match row.get_ref(index)? {
            rusqlite::types::ValueRef::Null => Value::Null,
            rusqlite::types::ValueRef::Integer(value) => Value::Integer(value),
            rusqlite::types::ValueRef::Real(value) => Value::Real(value),
            rusqlite::types::ValueRef::Text(bytes) => {
                Value::Text(String::from_utf8_lossy(bytes).into_owned())
            }
            rusqlite::types::ValueRef::Blob(bytes) => Value::Blob(bytes.to_vec()),
        };
        values.push(value);
    }
    Ok(Row::owned(names.to_vec(), values))
}

#[cfg(feature = "postgres")]
fn is_insert_sql(sql: &str) -> bool {
    let trimmed = sql.trim_start();
    trimmed
        .get(..6)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("insert"))
}

/// One execution observation from the backend-neutral SQL facade.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatementAction {
    Prepared,
    Executed,
    Queried,
    Batch,
}

/// One prepared or executed statement, without bound parameter values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatementExecution {
    pub statement: String,
    pub action: StatementAction,
    pub rows_affected: Option<usize>,
    pub rows_returned: Option<usize>,
}

/// Transaction-local evidence collected by all prepare/execute/query paths.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExecutionTrace {
    statements: Vec<StatementExecution>,
}

impl ExecutionTrace {
    /// All SQL prepare and execution events in order.
    pub fn statements(&self) -> &[StatementExecution] {
        &self.statements
    }

    pub(crate) fn record(
        &mut self,
        statement: &str,
        action: StatementAction,
        rows_affected: Option<usize>,
        rows_returned: Option<usize>,
    ) {
        self.statements.push(StatementExecution {
            statement: statement.to_owned(),
            action,
            rows_affected,
            rows_returned,
        });
    }
}

pub(crate) type SharedExecutionTrace = std::rc::Rc<std::cell::RefCell<ExecutionTrace>>;

/// One prepared statement with its borrowed backend handle.
pub struct Statement<'conn> {
    sqlite: Option<rusqlite::CachedStatement<'conn>>,
    #[cfg(feature = "postgres")]
    pg: Option<(&'conn PgSession, Arc<tokio_postgres::Statement>)>,
    #[cfg(feature = "postgres")]
    is_insert: bool,
    statement: String,
    trace: SharedExecutionTrace,
    _marker: PhantomData<&'conn ()>,
}

impl Statement<'_> {
    /// Bind parameters and execute, returning the changed row count.
    pub fn execute(&mut self, params: impl Params) -> Result<usize> {
        let values = params.to_values();
        let changed = if let Some(statement) = self.sqlite.as_mut() {
            let bound = sqlite_values(&values);
            statement
                .execute(rusqlite::params_from_iter(bound.iter()))
                .map_err(map_sqlite_error)?
        } else {
            #[cfg(feature = "postgres")]
            if let Some((session, statement)) = self.pg.as_ref() {
                session.execute_prepared(statement.as_ref(), &values, self.is_insert)?
            } else {
                return Err(Error::Closed);
            }
            #[cfg(not(feature = "postgres"))]
            return Err(Error::Closed);
        };
        self.trace.borrow_mut().record(
            &self.statement,
            StatementAction::Executed,
            Some(changed),
            None,
        );
        Ok(changed)
    }

    fn query_rows(&mut self, values: &[Value]) -> Result<Vec<Row<'static>>> {
        let rows = if let Some(statement) = self.sqlite.as_mut() {
            let names: Vec<String> = statement.column_names().map(str::to_owned).collect();
            let bound = sqlite_values(values);
            let mapped = statement
                .query_map(rusqlite::params_from_iter(bound.iter()), |row| {
                    Ok(sqlite_row(row, &names))
                })
                .map_err(map_sqlite_error)?;
            let mut rows = Vec::new();
            for row in mapped {
                rows.push(row??);
            }
            rows
        } else {
            #[cfg(feature = "postgres")]
            if let Some((session, statement)) = self.pg.as_ref() {
                session.query_prepared(statement.as_ref(), values)?
            } else {
                return Err(Error::Closed);
            }
            #[cfg(not(feature = "postgres"))]
            return Err(Error::Closed);
        };
        self.trace.borrow_mut().record(
            &self.statement,
            StatementAction::Queried,
            None,
            Some(rows.len()),
        );
        Ok(rows)
    }

    /// Query all rows and map each one.
    pub fn query_map<P, F, T>(&mut self, params: P, mapper: F) -> Result<MappedRows<F>>
    where
        P: Params,
        F: FnMut(&Row<'_>) -> Result<T>,
    {
        let rows = self.query_rows(&params.to_values())?;
        Ok(MappedRows {
            rows: rows.into_iter(),
            mapper,
        })
    }

    /// Query one row and map it.
    pub fn query_row<P, F, T>(&mut self, params: P, mapper: F) -> Result<T>
    where
        P: Params,
        F: FnOnce(&Row<'_>) -> Result<T>,
    {
        let rows = self.query_rows(&params.to_values())?;
        let Some(row) = rows.first() else {
            return Err(Error::QueryReturnedNoRows);
        };
        mapper(row)
    }
}

/// One backend-neutral connection handle: SQLite's worker connection or a
/// leased PostgreSQL session, plus a transaction-local execution trace.
pub struct Connection<'a> {
    backend: ConnectionBackend<'a>,
    trace: SharedExecutionTrace,
}

enum ConnectionBackend<'a> {
    Sqlite(&'a mut rusqlite::Connection),
    #[cfg(feature = "postgres")]
    Postgres(&'a PgSession),
}

impl<'a> Connection<'a> {
    /// Construct an unobserved SQLite facade for non-transaction operations.
    pub fn sqlite(connection: &'a mut rusqlite::Connection) -> Self {
        Self::sqlite_with_trace(connection, std::rc::Rc::default())
    }

    pub(crate) fn sqlite_with_trace(
        connection: &'a mut rusqlite::Connection,
        trace: SharedExecutionTrace,
    ) -> Self {
        Self {
            backend: ConnectionBackend::Sqlite(connection),
            trace,
        }
    }

    /// Construct an unobserved PostgreSQL facade for non-transaction operations.
    #[cfg(feature = "postgres")]
    pub fn postgres(session: &'a PgSession) -> Self {
        Self::postgres_with_trace(session, std::rc::Rc::default())
    }

    #[cfg(feature = "postgres")]
    pub(crate) fn postgres_with_trace(session: &'a PgSession, trace: SharedExecutionTrace) -> Self {
        Self {
            backend: ConnectionBackend::Postgres(session),
            trace,
        }
    }

    /// Snapshot statements observed so far, with no parameter values.
    pub fn execution_trace(&self) -> ExecutionTrace {
        self.trace.borrow().clone()
    }

    /// Whether this connection is backed by PostgreSQL.
    pub fn is_postgres(&self) -> bool {
        #[cfg(feature = "postgres")]
        {
            matches!(self.backend, ConnectionBackend::Postgres(_))
        }
        #[cfg(not(feature = "postgres"))]
        {
            false
        }
    }

    pub fn prepare(&self, sql: &str) -> Result<Statement<'_>> {
        #[cfg(feature = "postgres")]
        let is_insert = is_insert_sql(sql);
        let statement = match &self.backend {
            ConnectionBackend::Sqlite(connection) => Statement {
                sqlite: Some(connection.prepare_cached(sql).map_err(map_sqlite_error)?),
                #[cfg(feature = "postgres")]
                pg: None,
                #[cfg(feature = "postgres")]
                is_insert,
                statement: sql.to_owned(),
                trace: std::rc::Rc::clone(&self.trace),
                _marker: PhantomData,
            },
            #[cfg(feature = "postgres")]
            ConnectionBackend::Postgres(session) => Statement {
                sqlite: None,
                pg: Some((session, session.prepare(sql)?)),
                is_insert,
                statement: sql.to_owned(),
                trace: std::rc::Rc::clone(&self.trace),
                _marker: PhantomData,
            },
        };
        self.trace
            .borrow_mut()
            .record(sql, StatementAction::Prepared, None, None);
        Ok(statement)
    }

    pub fn execute(&self, sql: &str, params: impl Params) -> Result<usize> {
        self.prepare(sql)?.execute(params)
    }

    /// The explicit row-lock suffix for this backend.
    ///
    /// SQLite's single serialized transaction context already owns the write
    /// gate, so it needs no row-locking clause. PostgreSQL concurrent sessions
    /// need `FOR UPDATE` on any read that participates in a check-then-write
    /// command. Domain operations append this adapter-owned primitive to the
    /// read they rely on; SQL text is never translated or rewritten.
    pub fn row_lock_clause(&self) -> &'static str {
        match &self.backend {
            ConnectionBackend::Sqlite(_) => "",
            #[cfg(feature = "postgres")]
            ConnectionBackend::Postgres(_) => " FOR UPDATE",
        }
    }

    pub fn execute_batch(&self, sql: &str) -> Result<()> {
        match &self.backend {
            ConnectionBackend::Sqlite(connection) => {
                connection.execute_batch(sql).map_err(map_sqlite_error)?;
            }
            #[cfg(feature = "postgres")]
            ConnectionBackend::Postgres(session) => session.batch_execute(sql)?,
        }
        self.trace
            .borrow_mut()
            .record(sql, StatementAction::Batch, None, None);
        Ok(())
    }

    pub fn query_row<T, P, F>(&self, sql: &str, params: P, mapper: F) -> Result<T>
    where
        P: Params,
        F: FnOnce(&Row<'_>) -> Result<T>,
    {
        self.prepare(sql)?.query_row(params, mapper)
    }

    pub fn changes(&self) -> usize {
        match &self.backend {
            ConnectionBackend::Sqlite(connection) => {
                usize::try_from(connection.changes()).unwrap_or(usize::MAX)
            }
            #[cfg(feature = "postgres")]
            ConnectionBackend::Postgres(session) => session.last_changes.load(Ordering::Relaxed),
        }
    }

    /// The identity value of the last successful insert on this session.
    ///
    /// SQLite reads its connection-scoped value immediately. PostgreSQL
    /// resolves `eggpool_lastval()` lazily only after an insert that may have
    /// generated an identity and only when a caller asks for the value; a
    /// failure is returned rather than reported as a stale identity.
    pub fn last_insert_rowid(&self) -> Result<i64> {
        match &self.backend {
            ConnectionBackend::Sqlite(connection) => Ok(connection.last_insert_rowid()),
            #[cfg(feature = "postgres")]
            ConnectionBackend::Postgres(session) => session.resolve_last_insert_id(),
        }
    }
}

#[cfg(feature = "postgres")]
impl std::fmt::Debug for Connection<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.backend {
            ConnectionBackend::Sqlite(_) => formatter.write_str("Connection::Sqlite"),
            ConnectionBackend::Postgres(_) => formatter.write_str("Connection::Postgres"),
        }
    }
}

#[cfg(not(feature = "postgres"))]
impl std::fmt::Debug for Connection<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.backend {
            ConnectionBackend::Sqlite(_) => formatter.write_str("Connection::Sqlite"),
        }
    }
}

#[cfg(feature = "postgres")]
mod pg {
    use super::*;
    use std::collections::{HashMap, VecDeque};
    use tokio_postgres::types::{FromSql as PgFromSql, ToSql as PgToSql, Type as PgType};

    /// Maximum number of prepared statements retained on one physical
    /// PostgreSQL connection.
    pub(crate) const PG_STATEMENT_CACHE_CAPACITY: usize = 256;

    /// A bounded, deterministic first-in/first-out cache of prepared
    /// statements owned by one physical connection. Statements belong to the
    /// connection that prepared them and are dropped with it.
    #[derive(Debug)]
    pub(crate) struct StatementCache<T> {
        capacity: usize,
        state: std::sync::Mutex<StatementCacheState<T>>,
    }

    #[derive(Debug)]
    struct StatementCacheState<T> {
        entries: HashMap<String, Arc<T>>,
        order: VecDeque<String>,
    }

    impl<T> StatementCache<T> {
        #[must_use]
        pub(crate) fn new(capacity: usize) -> Self {
            Self {
                capacity: capacity.max(1),
                state: std::sync::Mutex::new(StatementCacheState {
                    entries: HashMap::new(),
                    order: VecDeque::new(),
                }),
            }
        }

        pub(crate) fn get(&self, key: &str) -> Option<Arc<T>> {
            let state = self.state.lock().unwrap_or_else(|error| error.into_inner());
            state.entries.get(key).cloned()
        }

        pub(crate) fn insert(&self, key: String, value: Arc<T>) -> Arc<T> {
            let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
            if let Some(entry) = state.entries.get_mut(&key) {
                *entry = Arc::clone(&value);
                return value;
            }
            while state.entries.len() >= self.capacity {
                let Some(oldest) = state.order.pop_front() else {
                    break;
                };
                state.entries.remove(&oldest);
            }
            state.order.push_back(key.clone());
            state.entries.insert(key, Arc::clone(&value));
            value
        }
    }

    /// Prepared-statement cache for one physical PostgreSQL pool slot.
    pub(crate) type PgStatementCache = StatementCache<tokio_postgres::Statement>;

    /// A leased PostgreSQL session pinned to one blocking thread.
    pub struct PgSession {
        client: Arc<tokio_postgres::Client>,
        handle: tokio::runtime::Handle,
        statements: Arc<PgStatementCache>,
        pub(super) last_changes: AtomicUsize,
        pub(super) last_insert_id: AtomicI64,
        pending_lastval: AtomicBool,
    }

    impl PgSession {
        #[must_use]
        pub(crate) fn new(
            client: Arc<tokio_postgres::Client>,
            handle: tokio::runtime::Handle,
            statements: Arc<PgStatementCache>,
        ) -> Self {
            Self {
                client,
                handle,
                statements,
                last_changes: AtomicUsize::new(0),
                last_insert_id: AtomicI64::new(0),
                pending_lastval: AtomicBool::new(false),
            }
        }

        pub fn client(&self) -> &tokio_postgres::Client {
            self.client.as_ref()
        }

        pub fn handle(&self) -> &tokio::runtime::Handle {
            &self.handle
        }

        pub(super) fn block_on<F: std::future::Future>(&self, future: F) -> F::Output {
            let _entered = self.handle.enter();
            block_on(future)
        }

        pub(crate) fn prepare(&self, sql: &str) -> Result<Arc<tokio_postgres::Statement>> {
            let adapted = postgres_sql(sql);
            if let Some(statement) = self.statements.get(&adapted) {
                return Ok(statement);
            }
            let statement = Arc::new(
                self.block_on(self.client.prepare(&adapted))
                    .map_err(|error| classify_pg_error("prepare", &error))?,
            );
            Ok(self.statements.insert(adapted, statement))
        }

        pub(super) fn execute_prepared(
            &self,
            statement: &tokio_postgres::Statement,
            values: &[Value],
            is_insert: bool,
        ) -> Result<usize> {
            let bound = bind_pg_params(statement, values)?;
            let refs = bound_refs(&bound);
            let changed = self
                .block_on(self.client.execute(statement, &refs))
                .map_err(|error| classify_pg_error("execute", &error))?;
            let changed = usize::try_from(changed).unwrap_or(usize::MAX);
            self.last_changes.store(changed, Ordering::Relaxed);
            if is_insert && changed > 0 {
                // SQLite's `last_insert_rowid` returns the identity value of
                // the row an INSERT just produced. PostgreSQL's session-scoped
                // `lastval()` exposes the same fact for identity columns; the
                // lookup is deferred until a caller reads the id so an insert
                // that never needs the value pays no extra round trip.
                self.pending_lastval.store(true, Ordering::Relaxed);
            }
            Ok(changed)
        }

        /// Resolve a pending PostgreSQL identity read. `eggpool_lastval()`
        /// returns NULL (and SQLSTATE 55000 means the same thing when raised
        /// directly) for an insert into a table without an identity column:
        /// keep the previous identity, matching SQLite's table-preserving
        /// behavior. Any other database failure propagates to the caller.
        pub(super) fn resolve_last_insert_id(&self) -> Result<i64> {
            if !self.pending_lastval.load(Ordering::Relaxed) {
                return Ok(self.last_insert_id.load(Ordering::Relaxed));
            }
            let statement = self.prepare("SELECT eggpool_lastval()")?;
            match self.block_on(self.client.query_opt(statement.as_ref(), &[])) {
                Ok(Some(row)) => {
                    let id = row
                        .try_get::<_, Option<i64>>(0)
                        .map_err(|error| classify_pg_error("lastval", &error))?;
                    if let Some(id) = id {
                        self.last_insert_id.store(id, Ordering::Relaxed);
                    }
                    self.pending_lastval.store(false, Ordering::Relaxed);
                    Ok(self.last_insert_id.load(Ordering::Relaxed))
                }
                Ok(None) => {
                    self.pending_lastval.store(false, Ordering::Relaxed);
                    Ok(self.last_insert_id.load(Ordering::Relaxed))
                }
                Err(error) => {
                    if error
                        .as_db_error()
                        .is_some_and(|db_error| db_error.code().code() == "55000")
                    {
                        self.pending_lastval.store(false, Ordering::Relaxed);
                        Ok(self.last_insert_id.load(Ordering::Relaxed))
                    } else {
                        Err(classify_pg_error("lastval", &error))
                    }
                }
            }
        }

        pub(super) fn query_prepared(
            &self,
            statement: &tokio_postgres::Statement,
            values: &[Value],
        ) -> Result<Vec<Row<'static>>> {
            let bound = bind_pg_params(statement, values)?;
            let refs = bound_refs(&bound);
            let rows = self
                .block_on(self.client.query(statement, &refs))
                .map_err(|error| classify_pg_error("query", &error))?;
            let names: Vec<String> = statement
                .columns()
                .iter()
                .map(|column| column.name().to_owned())
                .collect();
            let mut decoded = Vec::with_capacity(rows.len());
            for row in &rows {
                let mut values = Vec::with_capacity(names.len());
                for (index, column) in row.columns().iter().enumerate() {
                    values.push(decode_pg_value(row, index, column.type_())?);
                }
                decoded.push(Row::owned(names.clone(), values));
            }
            Ok(decoded)
        }

        pub(super) fn batch_execute(&self, sql: &str) -> Result<()> {
            let adapted = postgres_sql(sql);
            self.block_on(self.client.batch_execute(&adapted))
                .map_err(|error| classify_pg_error("batch", &error))
        }

        pub(crate) fn batch_execute_raw(&self, sql: &str) -> Result<()> {
            self.block_on(self.client.batch_execute(sql))
                .map_err(|error| classify_pg_error("migration", &error))
        }

        pub(crate) fn execute_sql(&self, sql: &str, params: impl Params) -> Result<usize> {
            let statement = self.prepare(sql)?;
            let values = params.to_values();
            self.execute_prepared(&statement, &values, is_insert_sql(sql))
        }

        pub(crate) fn query_sql<T, P, F>(&self, sql: &str, params: P, mapper: F) -> Result<Vec<T>>
        where
            P: Params,
            F: FnMut(&Row<'_>) -> Result<T>,
        {
            let statement = self.prepare(sql)?;
            let rows = self.query_prepared(&statement, &params.to_values())?;
            rows.iter().map(mapper).collect()
        }
    }

    /// Translate SQLite placeholder syntax to PostgreSQL's positional syntax.
    ///
    /// The scanner skips quoted literals, quoted identifiers, and comments, so
    /// a question mark or a `json_object` call inside text is never changed.
    /// `?N` becomes `$N`; a bare `?` takes the next free position and keeps
    /// the numbering consistent with later explicit positions. The one
    /// namespace qualification is `public.json_object`, because PostgreSQL 17
    /// resolves the unqualified name to `pg_catalog.json_object` before the
    /// baseline compatibility function.
    pub fn postgres_sql(sql: &str) -> String {
        let bytes = sql.as_bytes();
        let mut output = String::with_capacity(sql.len() + 8);
        let mut index = 0usize;
        let mut next_auto = 1u32;
        while index < bytes.len() {
            let byte = bytes[index];
            match byte {
                b'\'' | b'"' => {
                    let quote = byte;
                    output.push(quote as char);
                    index += 1;
                    while index < bytes.len() {
                        if bytes[index] == quote {
                            output.push(quote as char);
                            index += 1;
                            if index < bytes.len() && bytes[index] == quote {
                                output.push(quote as char);
                                index += 1;
                            } else {
                                break;
                            }
                        } else if bytes[index].is_ascii() {
                            output.push(bytes[index] as char);
                            index += 1;
                        } else {
                            copy_char(&mut output, sql, &mut index);
                        }
                    }
                }
                b'-' if index + 1 < bytes.len() && bytes[index + 1] == b'-' => {
                    output.push_str("--");
                    index += 2;
                    while index < bytes.len() {
                        if bytes[index] == b'\n' {
                            output.push('\n');
                            index += 1;
                            break;
                        }
                        if bytes[index].is_ascii() {
                            output.push(bytes[index] as char);
                            index += 1;
                        } else {
                            copy_char(&mut output, sql, &mut index);
                        }
                    }
                }
                b'/' if index + 1 < bytes.len() && bytes[index + 1] == b'*' => {
                    output.push_str("/*");
                    index += 2;
                    let mut depth = 1u32;
                    while index < bytes.len() && depth > 0 {
                        if index + 1 < bytes.len()
                            && bytes[index] == b'/'
                            && bytes[index + 1] == b'*'
                        {
                            output.push_str("/*");
                            index += 2;
                            depth += 1;
                        } else if index + 1 < bytes.len()
                            && bytes[index] == b'*'
                            && bytes[index + 1] == b'/'
                        {
                            output.push_str("*/");
                            index += 2;
                            depth -= 1;
                        } else if bytes[index].is_ascii() {
                            output.push(bytes[index] as char);
                            index += 1;
                        } else {
                            copy_char(&mut output, sql, &mut index);
                        }
                    }
                }
                b'?' => {
                    let mut cursor = index + 1;
                    let mut explicit = 0u32;
                    let mut digits = 0u32;
                    while cursor < bytes.len() && bytes[cursor].is_ascii_digit() {
                        explicit = explicit
                            .saturating_mul(10)
                            .saturating_add(u32::from(bytes[cursor] - b'0'));
                        digits += 1;
                        cursor += 1;
                    }
                    if digits > 0 {
                        output.push('$');
                        output.push_str(&explicit.to_string());
                        next_auto = next_auto.max(explicit.saturating_add(1));
                        index = cursor;
                    } else {
                        output.push('$');
                        output.push_str(&next_auto.to_string());
                        next_auto = next_auto.saturating_add(1);
                        index += 1;
                    }
                }
                byte if byte.is_ascii_alphabetic() || byte == b'_' => {
                    let start = index;
                    while index < bytes.len()
                        && (bytes[index].is_ascii_alphanumeric() || bytes[index] == b'_')
                    {
                        index += 1;
                    }
                    let word = &sql[start..index];
                    let qualified = start > 0
                        && (bytes[start - 1] == b'.'
                            || bytes[start - 1].is_ascii_alphanumeric()
                            || bytes[start - 1] == b'_');
                    if word == "json_object" && !qualified {
                        let mut cursor = index;
                        while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
                            cursor += 1;
                        }
                        if cursor < bytes.len() && bytes[cursor] == b'(' {
                            output.push_str("public.json_object");
                            continue;
                        }
                    }
                    output.push_str(word);
                }
                byte if byte.is_ascii() => {
                    output.push(byte as char);
                    index += 1;
                }
                _ => copy_char(&mut output, sql, &mut index),
            }
        }
        output
    }

    fn copy_char(output: &mut String, sql: &str, index: &mut usize) {
        let ch = sql[*index..].chars().next().expect("char boundary");
        output.push(ch);
        *index += ch.len_utf8();
    }

    fn bound_refs(bound: &[Box<dyn PgToSql + Sync + Send>]) -> Vec<&(dyn PgToSql + Sync)> {
        bound
            .iter()
            .map(|parameter| &**parameter as &(dyn PgToSql + Sync))
            .collect()
    }

    fn incompatible(index: usize, expected: &str) -> Error {
        Error::ToSqlConversionFailure(Box::new(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("parameter {} cannot bind as {expected}", index + 1),
        )))
    }

    fn bind_bool(value: &Value, index: usize) -> Result<Option<bool>> {
        match value {
            Value::Null => Ok(None),
            Value::Boolean(value) => Ok(Some(*value)),
            Value::Integer(value) => Ok(Some(*value != 0)),
            _ => Err(incompatible(index, "BOOLEAN")),
        }
    }

    fn bind_i16(value: &Value, index: usize) -> Result<Option<i16>> {
        match value {
            Value::Null => Ok(None),
            Value::Boolean(value) => Ok(Some(i16::from(*value))),
            Value::Integer(value) => i16::try_from(*value)
                .map(Some)
                .map_err(|_| incompatible(index, "SMALLINT")),
            _ => Err(incompatible(index, "SMALLINT")),
        }
    }

    fn bind_i32(value: &Value, index: usize) -> Result<Option<i32>> {
        match value {
            Value::Null => Ok(None),
            Value::Boolean(value) => Ok(Some(i32::from(*value))),
            Value::Integer(value) => i32::try_from(*value)
                .map(Some)
                .map_err(|_| incompatible(index, "INTEGER")),
            _ => Err(incompatible(index, "INTEGER")),
        }
    }

    fn bind_i64(value: &Value, index: usize) -> Result<Option<i64>> {
        match value {
            Value::Null => Ok(None),
            Value::Boolean(value) => Ok(Some(i64::from(*value))),
            Value::Integer(value) => Ok(Some(*value)),
            _ => Err(incompatible(index, "BIGINT")),
        }
    }

    fn bind_f64(value: &Value, index: usize) -> Result<Option<f64>> {
        match value {
            Value::Null => Ok(None),
            Value::Boolean(value) => Ok(Some(if *value { 1.0 } else { 0.0 })),
            Value::Integer(value) => Ok(Some(*value as f64)),
            Value::Real(value) => Ok(Some(*value)),
            _ => Err(incompatible(index, "DOUBLE PRECISION")),
        }
    }

    fn bind_text(value: &Value, index: usize) -> Result<Option<String>> {
        match value {
            Value::Null => Ok(None),
            Value::Text(value) => Ok(Some(value.clone())),
            Value::Integer(value) => Ok(Some(value.to_string())),
            Value::Real(value) => Ok(Some(value.to_string())),
            Value::Boolean(value) => Ok(Some(if *value { "1" } else { "0" }.to_owned())),
            _ => Err(incompatible(index, "TEXT")),
        }
    }

    fn bind_bytes(value: &Value, index: usize) -> Result<Option<Vec<u8>>> {
        match value {
            Value::Null => Ok(None),
            Value::Blob(value) => Ok(Some(value.clone())),
            Value::Text(value) => Ok(Some(value.as_bytes().to_vec())),
            _ => Err(incompatible(index, "BYTEA")),
        }
    }

    fn bind_pg_params(
        statement: &tokio_postgres::Statement,
        values: &[Value],
    ) -> Result<Vec<Box<dyn PgToSql + Sync + Send>>> {
        let parameters = statement.params();
        if parameters.len() != values.len() {
            return Err(Error::InvalidParameterCount {
                expected: parameters.len(),
                actual: values.len(),
            });
        }
        let mut bound: Vec<Box<dyn PgToSql + Sync + Send>> = Vec::with_capacity(values.len());
        for (index, (kind, value)) in parameters.iter().zip(values).enumerate() {
            let parameter: Box<dyn PgToSql + Sync + Send> = if *kind == PgType::BOOL {
                Box::new(bind_bool(value, index)?)
            } else if *kind == PgType::INT2 {
                Box::new(bind_i16(value, index)?)
            } else if *kind == PgType::INT4 {
                Box::new(bind_i32(value, index)?)
            } else if *kind == PgType::INT8 || *kind == PgType::OID {
                Box::new(bind_i64(value, index)?)
            } else if *kind == PgType::FLOAT4 || *kind == PgType::FLOAT8 {
                Box::new(bind_f64(value, index)?)
            } else if *kind == PgType::TEXT
                || *kind == PgType::VARCHAR
                || *kind == PgType::BPCHAR
                || *kind == PgType::NAME
                || *kind == PgType::UNKNOWN
            {
                Box::new(bind_text(value, index)?)
            } else if *kind == PgType::BYTEA {
                Box::new(bind_bytes(value, index)?)
            } else {
                return Err(Error::Backend {
                    detail: format!(
                        "unsupported postgres parameter type oid {} at position {}",
                        kind.oid(),
                        index + 1
                    ),
                });
            };
            bound.push(parameter);
        }
        Ok(bound)
    }

    /// The raw binary payload of one PostgreSQL NUMERIC value.
    ///
    /// The driver has no numeric feature enabled in this build, so the adapter
    /// decodes the base-10000 wire representation itself and exposes either an
    /// exact BIGINT-shaped integer or the nearest double precision value.
    struct PgNumeric(Vec<u8>);

    impl<'a> PgFromSql<'a> for PgNumeric {
        fn from_sql(
            _kind: &PgType,
            raw: &'a [u8],
        ) -> std::result::Result<Self, Box<dyn std::error::Error + Sync + Send>> {
            Ok(Self(raw.to_vec()))
        }

        fn accepts(kind: &PgType) -> bool {
            *kind == PgType::NUMERIC
        }
    }

    fn decode_pg_numeric(bytes: &[u8]) -> Option<Value> {
        if bytes.len() < 8 {
            return None;
        }
        let ndigits = i16::from_be_bytes([bytes[0], bytes[1]]);
        let weight = i16::from_be_bytes([bytes[2], bytes[3]]);
        let sign = u16::from_be_bytes([bytes[4], bytes[5]]);
        let _scale = u16::from_be_bytes([bytes[6], bytes[7]]);
        let ndigits = usize::try_from(ndigits).ok()?;
        if bytes.len() != 8 + ndigits * 2 {
            return None;
        }
        if sign == 0xC000 {
            return Some(Value::Real(f64::NAN));
        }
        if sign == 0xD000 {
            return Some(Value::Real(f64::INFINITY));
        }
        if sign == 0xF000 {
            return Some(Value::Real(f64::NEG_INFINITY));
        }
        let negative = sign == 0x4000;
        let mut digits = Vec::with_capacity(ndigits);
        for index in 0..ndigits {
            let offset = 8 + index * 2;
            let digit = i16::from_be_bytes([bytes[offset], bytes[offset + 1]]);
            if !(0..10_000).contains(&digit) {
                return None;
            }
            digits.push(i64::from(digit));
        }
        let fractional_start = if weight >= 0 {
            usize::try_from(weight).ok()?.saturating_add(1)
        } else {
            0
        };
        let fractional = digits
            .iter()
            .skip(fractional_start.min(digits.len()))
            .any(|digit| *digit != 0);
        if !fractional {
            let mut integer: i128 = 0;
            let integer_groups = if weight >= 0 {
                usize::try_from(weight).ok()?.saturating_add(1)
            } else {
                0
            };
            let present = integer_groups.min(digits.len());
            let mut overflow = false;
            for digit in digits.iter().take(present) {
                match integer
                    .checked_mul(10_000)
                    .and_then(|value| value.checked_add(i128::from(*digit)))
                {
                    Some(value) => integer = value,
                    None => {
                        overflow = true;
                        break;
                    }
                }
            }
            if !overflow && integer_groups > present {
                let missing = integer_groups - present;
                for _ in 0..missing {
                    match integer.checked_mul(10_000) {
                        Some(value) => integer = value,
                        None => {
                            overflow = true;
                            break;
                        }
                    }
                }
            }
            if !overflow {
                let signed = if negative { -integer } else { integer };
                if let Ok(value) = i64::try_from(signed) {
                    return Some(Value::Integer(value));
                }
            }
        }
        let mut mantissa = 0.0_f64;
        for digit in &digits {
            mantissa = mantissa * 10_000.0 + *digit as f64;
        }
        let shift = (i32::from(weight) - i32::try_from(ndigits).ok()? + 1) * 4;
        let mut value = mantissa * 10.0_f64.powi(shift);
        if negative {
            value = -value;
        }
        Some(Value::Real(value))
    }

    fn decode_pg_value(row: &tokio_postgres::Row, index: usize, kind: &PgType) -> Result<Value> {
        let decode_failure = |error: &tokio_postgres::Error| classify_pg_error("decode", error);
        let value = if *kind == PgType::VOID {
            Value::Null
        } else if *kind == PgType::BOOL {
            row.try_get::<_, Option<bool>>(index)
                .map_err(|error| decode_failure(&error))?
                .map_or(Value::Null, Value::Boolean)
        } else if *kind == PgType::INT2 {
            row.try_get::<_, Option<i16>>(index)
                .map_err(|error| decode_failure(&error))?
                .map_or(Value::Null, |value| Value::Integer(i64::from(value)))
        } else if *kind == PgType::INT4 {
            row.try_get::<_, Option<i32>>(index)
                .map_err(|error| decode_failure(&error))?
                .map_or(Value::Null, |value| Value::Integer(i64::from(value)))
        } else if *kind == PgType::INT8 {
            row.try_get::<_, Option<i64>>(index)
                .map_err(|error| decode_failure(&error))?
                .map_or(Value::Null, Value::Integer)
        } else if *kind == PgType::OID {
            row.try_get::<_, Option<u32>>(index)
                .map_err(|error| decode_failure(&error))?
                .map_or(Value::Null, |value| Value::Integer(i64::from(value)))
        } else if *kind == PgType::FLOAT4 {
            row.try_get::<_, Option<f32>>(index)
                .map_err(|error| decode_failure(&error))?
                .map_or(Value::Null, |value| Value::Real(f64::from(value)))
        } else if *kind == PgType::FLOAT8 {
            row.try_get::<_, Option<f64>>(index)
                .map_err(|error| decode_failure(&error))?
                .map_or(Value::Null, Value::Real)
        } else if *kind == PgType::TEXT
            || *kind == PgType::VARCHAR
            || *kind == PgType::BPCHAR
            || *kind == PgType::NAME
            || *kind == PgType::UNKNOWN
        {
            row.try_get::<_, Option<String>>(index)
                .map_err(|error| decode_failure(&error))?
                .map_or(Value::Null, Value::Text)
        } else if *kind == PgType::NUMERIC {
            let raw = row
                .try_get::<_, Option<PgNumeric>>(index)
                .map_err(|error| decode_failure(&error))?;
            match raw {
                None => Value::Null,
                Some(raw) => decode_pg_numeric(&raw.0).ok_or_else(|| Error::Backend {
                    detail: format!("invalid postgres numeric value at position {}", index + 1),
                })?,
            }
        } else if *kind == PgType::BYTEA {
            row.try_get::<_, Option<Vec<u8>>>(index)
                .map_err(|error| decode_failure(&error))?
                .map_or(Value::Null, Value::Blob)
        } else {
            return Err(Error::Backend {
                detail: format!(
                    "unsupported postgres column type oid {} at position {}",
                    kind.oid(),
                    index + 1
                ),
            });
        };
        Ok(value)
    }

    /// Classify a driver failure by SQLSTATE and constraint name only.
    pub fn classify_pg_error(operation: &str, error: &tokio_postgres::Error) -> Error {
        if let Some(db_error) = error.as_db_error() {
            return classify_pg_sqlstate(operation, db_error.code().code(), db_error.constraint());
        }
        if error.is_closed() {
            return Error::Closed;
        }
        // Only the I/O error kind crosses this boundary; server text,
        // addresses, and connection parameters are never included.
        let mut source: Option<&(dyn std::error::Error + 'static)> = Some(error);
        let mut kind = None;
        while let Some(current) = source {
            if let Some(io_error) = current.downcast_ref::<std::io::Error>() {
                kind = Some(io_error.kind());
                break;
            }
            source = current.source();
        }
        let detail = match kind {
            Some(kind) => format!("connection failure ({kind:?})"),
            None => "connection failure".to_owned(),
        };
        Error::Unavailable { detail }
    }

    /// Pure SQLSTATE classification over the operation, code, and optional
    /// constraint name. Only the redacted classification crosses this
    /// boundary; server text, addresses, and connection parameters are never
    /// included.
    fn classify_pg_sqlstate(operation: &str, code: &str, constraint: Option<&str>) -> Error {
        let detail = match constraint {
            Some(name) => format!("sqlstate {code} constraint {name}"),
            None => format!("sqlstate {code}"),
        };
        match code {
            "55P03" | "57014" => Error::Busy {
                operation: operation.to_owned(),
                detail,
            },
            "23505" => Error::Constraint {
                operation: operation.to_owned(),
                detail,
                conflict: true,
            },
            "23502" | "23503" | "23514" | "23P01" => Error::Constraint {
                operation: operation.to_owned(),
                detail,
                conflict: false,
            },
            "40001" | "40P01" => Error::Serialization {
                operation: operation.to_owned(),
                detail,
            },
            "25006" => Error::ReadOnly,
            "57P01" | "57P02" | "57P03" | "3D000" | "53300" => Error::Unavailable { detail },
            code if code.starts_with("08") || code.starts_with("28") => {
                Error::Unavailable { detail }
            }
            _ => Error::Backend { detail },
        }
    }

    /// Minimal executor for driving the async client from a blocking thread.
    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        struct ThreadWaker(Thread);
        impl Wake for ThreadWaker {
            fn wake(self: Arc<Self>) {
                self.0.unpark();
            }
            fn wake_by_ref(self: &Arc<Self>) {
                self.0.unpark();
            }
        }
        let mut future = Box::pin(future);
        let waker = Waker::from(Arc::new(ThreadWaker(thread::current())));
        let mut context = Context::from_waker(&waker);
        loop {
            match Pin::as_mut(&mut future).poll(&mut context) {
                Poll::Ready(output) => return output,
                Poll::Pending => thread::park_timeout(Duration::from_millis(50)),
            }
        }
    }

    #[cfg(test)]
    mod sqlstate_tests {
        use super::classify_pg_sqlstate;
        use crate::db::sql::Error;

        #[test]
        fn lock_timeout_and_cancellation_classify_as_busy() {
            for code in ["55P03", "57014"] {
                let error = classify_pg_sqlstate("query", code, None);
                assert!(
                    matches!(error, Error::Busy { detail, .. } if detail == format!("sqlstate {code}")),
                    "{code} did not classify as busy"
                );
            }
        }

        #[test]
        fn serialization_and_conflict_codes_keep_their_classes() {
            for code in ["40001", "40P01"] {
                assert!(matches!(
                    classify_pg_sqlstate("query", code, None),
                    Error::Serialization { .. }
                ));
            }
            assert!(matches!(
                classify_pg_sqlstate("query", "23505", Some("requests_proxy_request_id_key")),
                Error::Constraint { conflict: true, .. }
            ));
            assert!(matches!(
                classify_pg_sqlstate("query", "23514", None),
                Error::Constraint {
                    conflict: false,
                    ..
                }
            ));
        }

        #[test]
        fn unclassified_code_stays_a_backend_failure() {
            assert!(matches!(
                classify_pg_sqlstate("query", "XX000", None),
                Error::Backend { detail } if detail == "sqlstate XX000"
            ));
        }
    }

    #[cfg(test)]
    mod cache_tests {
        use super::{PG_STATEMENT_CACHE_CAPACITY, StatementCache};
        use std::sync::Arc;

        #[test]
        fn cached_statement_is_reused_until_evicted() {
            let cache = StatementCache::<u32>::new(2);
            let first = cache.insert("first".to_owned(), Arc::new(1));
            let second = cache.insert("second".to_owned(), Arc::new(2));
            assert!(Arc::ptr_eq(
                &first,
                &cache.get("first").expect("first entry is cached")
            ));
            assert!(Arc::ptr_eq(
                &second,
                &cache.get("second").expect("second entry is cached")
            ));
            let third = cache.insert("third".to_owned(), Arc::new(3));
            assert!(
                cache.get("first").is_none(),
                "the oldest entry is evicted at the bound"
            );
            assert!(cache.get("second").is_some());
            assert!(Arc::ptr_eq(
                &third,
                &cache.get("third").expect("newest entry is cached")
            ));
            assert_eq!(cache.state.lock().expect("cache lock").entries.len(), 2);
        }

        #[test]
        fn replacing_an_existing_key_does_not_grow_or_evict() {
            let cache = StatementCache::<u32>::new(2);
            cache.insert("first".to_owned(), Arc::new(1));
            cache.insert("second".to_owned(), Arc::new(2));
            let replacement = cache.insert("first".to_owned(), Arc::new(11));
            assert!(Arc::ptr_eq(
                &replacement,
                &cache.get("first").expect("replaced entry is cached")
            ));
            assert_eq!(cache.state.lock().expect("cache lock").entries.len(), 2);
            assert!(cache.get("second").is_some(), "no peer entry is evicted");
        }

        #[test]
        fn default_cache_capacity_is_bounded() {
            assert_eq!(PG_STATEMENT_CACHE_CAPACITY, 256);
            let cache = StatementCache::<u32>::new(PG_STATEMENT_CACHE_CAPACITY);
            for index in 0..(PG_STATEMENT_CACHE_CAPACITY + 32) {
                cache.insert(format!("statement-{index}"), Arc::new(index as u32));
            }
            assert_eq!(
                cache.state.lock().expect("cache lock").entries.len(),
                PG_STATEMENT_CACHE_CAPACITY,
                "the cache never exceeds its bound"
            );
            assert!(cache.get("statement-0").is_none());
            assert!(cache.get("statement-31").is_none());
            assert!(cache.get("statement-32").is_some());
        }

        #[test]
        fn caches_are_independent_per_slot() {
            let first = StatementCache::<u32>::new(2);
            let second = StatementCache::<u32>::new(2);
            first.insert("SELECT 1".to_owned(), Arc::new(1));
            assert!(first.get("SELECT 1").is_some());
            assert!(
                second.get("SELECT 1").is_none(),
                "a statement prepared on one slot is never visible to another"
            );
        }
    }
}

#[cfg(feature = "postgres")]
pub(crate) use pg::{PG_STATEMENT_CACHE_CAPACITY, PgStatementCache};
#[cfg(feature = "postgres")]
pub use pg::{PgSession, classify_pg_error, postgres_sql};
