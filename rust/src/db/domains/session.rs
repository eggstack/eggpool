//! Browser-session persistence and the transaction-time session fence.
//!
//! Token generation, digest checks, and in-memory login throttling stay in
//! `crate::web_session`; this module owns the stored rows only.
use crate::db::sql;

use crate::db::sql::{OptionalExtension, params};

use crate::db::contract::{
    ConcurrencyRequirement, LockingRequirement, OperationKind, OperationSpec,
};
use crate::db::{Database, DatabaseError, ReadKind};

/// The idle window a browser session must be used within.
///
/// Authentication, the session fence check, and retention all compare
/// `last_used_at` against this one SQLite modifier, so a row retention
/// deletes and a row authentication rejects cannot drift apart.
pub(crate) const SESSION_IDLE_WINDOW: &str = "-12 hours";
const SESSION_REFRESH_WINDOW: &str = "-15 minutes";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Principal {
    pub session_id: String,
    pub user_id: String,
    pub username: String,
    pub role: String,
    pub must_change_password: bool,
    pub auth_epoch: i64,
    pub(crate) csrf_digest: String,
}

/// Transaction-time fence for browser-originated mutations. It binds a
/// mutation to the exact session and privilege snapshot admitted by
/// middleware, so revocation, password reset, role change, or disablement
/// before commit makes the write fail closed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SessionFence {
    session_id: String,
    user_id: String,
    role: String,
    auth_epoch: i64,
    must_change_password: bool,
}

impl SessionFence {
    pub(crate) fn from_principal(principal: &Principal) -> Self {
        Self {
            session_id: principal.session_id.clone(),
            user_id: principal.user_id.clone(),
            role: principal.role.clone(),
            auth_epoch: principal.auth_epoch,
            must_change_password: principal.must_change_password,
        }
    }

    pub(crate) fn validates_actor(
        &self,
        connection: &sql::Connection<'_>,
        actor_id: &str,
        require_admin: bool,
    ) -> Result<bool, sql::Error> {
        if self.must_change_password
            || actor_id != self.user_id
            || (require_admin && self.role != "admin")
        {
            return Ok(false);
        }
        self.validates_current_session(connection, actor_id)
    }

    pub(crate) fn validates_current_session(
        &self,
        connection: &sql::Connection<'_>,
        actor_id: &str,
    ) -> Result<bool, sql::Error> {
        if actor_id != self.user_id {
            return Ok(false);
        }
        let lock = connection.row_lock_clause();
        let user_query = format!(
            "SELECT id FROM users WHERE id = ?1 AND state = 'active' AND role = ?2 \
             AND must_change_password = ?3 AND auth_epoch = ?4{lock}"
        );
        let current_user = connection
            .query_row(
                &user_query,
                (
                    &self.user_id,
                    &self.role,
                    self.must_change_password,
                    self.auth_epoch,
                ),
                |row| row.get::<_, String>(0),
            )
            .optional()?;
        if current_user.is_none() {
            return Ok(false);
        }
        let session_query = format!(
            "SELECT id FROM web_sessions WHERE id = ?1 AND user_id = ?2 \
             AND revoked_at IS NULL AND expires_at > datetime('now') \
             AND last_used_at > datetime('now', ?3){lock}"
        );
        connection
            .query_row(
                &session_query,
                (&self.session_id, &self.user_id, SESSION_IDLE_WINDOW),
                |row| row.get::<_, String>(0),
            )
            .optional()
            .map(|session| session.is_some())
    }

    pub(crate) fn user_id(&self) -> &str {
        &self.user_id
    }
}

/// The stored material one authentication read returns before the caller
/// performs the constant-time digest check.
pub(crate) struct AuthenticatedSession {
    pub session_id: String,
    pub user_id: String,
    pub username: String,
    pub role: String,
    pub must_change_password: bool,
    pub auth_epoch: i64,
    pub stored_digest: String,
    pub csrf_digest: String,
    pub refresh_due: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionOperation {
    Issue,
    LoadForAuth,
    RefreshLastUsed,
    Revoke,
    RevokeUserSessions,
}

impl SessionOperation {
    pub const ALL: &'static [Self] = &[
        Self::Issue,
        Self::LoadForAuth,
        Self::RefreshLastUsed,
        Self::Revoke,
        Self::RevokeUserSessions,
    ];
}

/// The declared atomic contract for every session operation.
pub const fn session_operation_spec(operation: SessionOperation) -> OperationSpec {
    match operation {
        SessionOperation::Issue => OperationSpec {
            name: "web_sessions.issue",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::UniqueConstraint,
                constraints: &[
                    "web_sessions.selector unique",
                    "web_sessions.user_id references users(id)",
                    "users.state active conditional insert",
                ],
            },
        },
        SessionOperation::LoadForAuth => OperationSpec {
            name: "web_sessions.load_for_auth",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
        SessionOperation::RefreshLastUsed => OperationSpec {
            name: "web_sessions.refresh_last_used",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::SerializedTransaction,
                constraints: &["web_sessions.last_used_at conditional update"],
            },
        },
        SessionOperation::Revoke => OperationSpec {
            name: "web_sessions.revoke",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::RowLock,
                constraints: &[
                    "web_sessions.selector unique",
                    "web_sessions.revoked_at conditional update",
                ],
            },
        },
        SessionOperation::RevokeUserSessions => OperationSpec {
            name: "web_sessions.revoke_user_sessions",
            kind: OperationKind::Command,
            concurrency: ConcurrencyRequirement::AtomicCommand {
                locking: LockingRequirement::SerializedTransaction,
                constraints: &["web_sessions.user_id conditional update"],
            },
        },
    }
}

pub async fn issue_session(
    database: &Database,
    id: &str,
    user_id: &str,
    selector: &str,
    digest: &str,
    csrf_digest: &str,
) -> Result<(), DatabaseError> {
    let id = id.to_owned();
    let selector = selector.to_owned();
    let digest = digest.to_owned();
    let csrf_digest = csrf_digest.to_owned();
    let user_id = user_id.to_owned();
    database.sql_transaction_by_name("web_sessions.issue",move |connection| {
            let lock = connection.row_lock_clause();
            let query = format!(
                "SELECT id FROM users WHERE id = ?1 AND state = 'active'{lock}"
            );
            let active_user = connection
                .query_row(&query, [&user_id], |row| row.get::<_, String>(0))
                .optional()?;
            if active_user.is_none() {
                return Err(sql::Error::QueryReturnedNoRows);
            }
            connection.execute(
                "INSERT INTO web_sessions(id, user_id, selector, digest, csrf_digest, expires_at) \
                 SELECT ?1, id, ?2, ?3, ?4, datetime('now', '+7 days') FROM users WHERE id = ?5 AND state = 'active'",
                (&id, &selector, &digest, &csrf_digest, &user_id),
            )?;
            if connection.changes() != 1 {
                return Err(sql::Error::QueryReturnedNoRows);
            }
            Ok(())
        })
        .await
}

pub(crate) async fn load_session_for_auth(
    database: &Database,
    selector: String,
) -> Result<Option<AuthenticatedSession>, DatabaseError> {
    database
        .sql_call_with_read_kind(ReadKind::Session, move |connection| {
            connection
                .query_row(
                    "SELECT s.id, u.id, u.username, u.role, u.must_change_password, u.auth_epoch, \
                        s.digest, s.csrf_digest, \
                        CASE WHEN s.last_used_at < datetime('now', ?3) THEN 1 ELSE 0 END \
                 FROM web_sessions s JOIN users u ON u.id = s.user_id \
                 WHERE s.selector = ?1 AND s.revoked_at IS NULL \
                 AND s.expires_at > datetime('now') \
                 AND s.last_used_at > datetime('now', ?2) AND u.state = 'active'",
                    params![selector, SESSION_IDLE_WINDOW, SESSION_REFRESH_WINDOW],
                    |row| {
                        Ok(AuthenticatedSession {
                            session_id: row.get(0)?,
                            user_id: row.get(1)?,
                            username: row.get(2)?,
                            role: row.get(3)?,
                            must_change_password: row.get::<_, i64>(4)? != 0,
                            auth_epoch: row.get(5)?,
                            stored_digest: row.get(6)?,
                            csrf_digest: row.get(7)?,
                            refresh_due: row.get::<_, i64>(8)? != 0,
                        })
                    },
                )
                .optional()
        })
        .await
}

pub async fn refresh_last_used(database: &Database, selector: String) -> Result<(), DatabaseError> {
    database
        .sql_call(move |connection| {
            connection.execute(
                "UPDATE web_sessions SET last_used_at = datetime('now') \
                 WHERE selector = ?1 AND last_used_at < datetime('now', ?2)",
                params![selector, SESSION_REFRESH_WINDOW],
            )?;
            Ok(())
        })
        .await
}

pub async fn revoke_session<F>(
    database: &Database,
    selector: String,
    mut verify: F,
) -> Result<(), DatabaseError>
where
    F: FnMut(&str) -> bool + Send + 'static,
{
    database.sql_transaction_by_name("web_sessions.revoke",move |connection| {
            let lock = connection.row_lock_clause();
            let query = format!(
                "SELECT digest FROM web_sessions WHERE selector = ?1 AND revoked_at IS NULL{lock}"
            );
            let stored: Option<String> = connection
                .query_row(&query, [&selector], |row| row.get(0))
                .optional()?;
            if stored.as_deref().is_some_and(&mut verify) {
                connection.execute(
                    "UPDATE web_sessions SET revoked_at = datetime('now') WHERE selector = ?1 AND revoked_at IS NULL",
                    [&selector],
                )?;
            }
            Ok(())
        })
        .await
}

pub async fn revoke_user_sessions(database: &Database, user_id: &str) -> Result<(), DatabaseError> {
    let user_id = user_id.to_owned();
    database.sql_transaction_by_name("web_sessions.revoke_user_sessions",move |connection| {
            connection.execute(
                "UPDATE web_sessions SET revoked_at = datetime('now') WHERE user_id = ?1 AND revoked_at IS NULL",
                [&user_id],
            )?;
            Ok(())
        })
        .await
}

#[cfg(test)]
pub(crate) async fn insert_session_probe_user(
    database: &Database,
    id: &str,
) -> Result<(), DatabaseError> {
    let id = id.to_owned();
    database
        .sql_call(move |connection| {
            connection.execute(
                "INSERT INTO users(id, username, normalized_username, role, password_hash) \
                 VALUES (?1, ?1, ?1, 'admin', 'test-hash')",
                [&id],
            )?;
            Ok(())
        })
        .await
}
