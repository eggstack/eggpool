//! Catalog reads delegate to the typed database-domain operation.

use crate::db::{CatalogModel, Database, DatabaseError};

/// Read the durable global catalog rows.
pub(crate) async fn read_catalog_models(
    database: &Database,
) -> Result<Vec<CatalogModel>, DatabaseError> {
    crate::db::domains::catalog::read_models(database).await
}
