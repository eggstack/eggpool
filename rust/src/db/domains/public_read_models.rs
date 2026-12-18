//! One-acquisition read model for public directory, model, sitemap, and comparison pages.

use std::collections::BTreeSet;

use tokio_rusqlite::rusqlite::Connection;

use crate::db::contract::{ConcurrencyRequirement, OperationKind, OperationSpec};
use crate::db::{CatalogModel, Database, DatabaseError};
use crate::public_offering::{
    PublishedOffering, PublishedRead, published_from_declared, resolve_comparison_pair,
};
use crate::public_site_content::PublicRate;
use crate::public_stats::{PublicBenchmarkInputs, PublicModelBenchmarks};

use super::{public_offering, public_site_content, public_stats};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PublicReadModelOperation {
    PublishedPageInputs,
}

impl PublicReadModelOperation {
    pub const ALL: &'static [Self] = &[Self::PublishedPageInputs];
}

pub const fn public_read_model_operation_spec(
    operation: PublicReadModelOperation,
) -> OperationSpec {
    match operation {
        PublicReadModelOperation::PublishedPageInputs => OperationSpec {
            name: "public_read_model.published_page_inputs",
            kind: OperationKind::Read,
            concurrency: ConcurrencyRequirement::SnapshotRead,
        },
    }
}

pub struct PublishedPageInputs {
    pub declared_model_ids: Option<Vec<String>>,
    pub catalog_models: Option<Vec<CatalogModel>>,
    pub rates: Option<Vec<PublicRate>>,
    pub benchmarks: Option<Vec<PublicModelBenchmarks>>,
    pub comparison_pair: Option<(String, String)>,
}

struct BenchmarkRead {
    inputs: PublicBenchmarkInputs,
    comparison_pair: Option<(String, String)>,
}

/// Keep catalog, offering, fresh rates, and conditional benchmarks in one gate acquisition.
pub(crate) async fn published_page_inputs(
    database: &Database,
    servable_model_ids: &[String],
    read: PublishedRead,
    hidden_sources: &BTreeSet<String>,
) -> Result<PublishedPageInputs, DatabaseError> {
    let servable_model_ids = servable_model_ids.to_vec();
    let hidden_sources = hidden_sources.clone();
    let (declared_model_ids, catalog_models, rates, benchmark_read) = database
        .call(move |connection| {
            let declared = public_offering::read_declared_on_connection(connection).ok();
            let catalog_models =
                crate::db::domains::catalog::read_models_on_connection(connection).ok();
            let rates = public_site_content::read_public_rates_on_connection(connection).ok();
            let benchmark_read = match (&declared, &catalog_models, &rates) {
                (Some(declared), Some(_), Some(_)) => {
                    let offering =
                        published_from_declared(declared.clone(), &servable_model_ids).ok();
                    offering.and_then(|offering| {
                        read_benchmarks(connection, &read, &offering, &hidden_sources)
                    })
                }
                _ => None,
            };
            Ok((declared, catalog_models, rates, benchmark_read))
        })
        .await?;
    let (benchmarks, comparison_pair) = match benchmark_read {
        Some(benchmarks) => (
            Some(benchmarks.inputs.into_groups()),
            benchmarks.comparison_pair,
        ),
        None => (None, None),
    };
    Ok(PublishedPageInputs {
        declared_model_ids,
        catalog_models,
        rates,
        benchmarks,
        comparison_pair,
    })
}

fn read_benchmarks(
    connection: &Connection,
    read: &PublishedRead,
    offering: &PublishedOffering,
    hidden_sources: &BTreeSet<String>,
) -> Option<BenchmarkRead> {
    let (model_ids, comparison_pair) = match read {
        PublishedRead::Directory | PublishedRead::Sitemap => return None,
        PublishedRead::Model(model_id) => {
            if !offering.published_model_ids.iter().any(|id| id == model_id) {
                return None;
            }
            (vec![model_id.clone()], None)
        }
        PublishedRead::Comparison(requested) => {
            let pair = resolve_comparison_pair(&offering.published_model_ids, requested.clone())?;
            (vec![pair.0.clone(), pair.1.clone()], Some(pair))
        }
    };
    let mut inputs = PublicBenchmarkInputs::new(&model_ids, hidden_sources);
    if let Some(rows) = public_stats::read_benchmark_inputs_on_connection(
        connection,
        &model_ids,
        inputs.configured_hidden(),
    ) {
        inputs.apply_rows(rows);
    }
    Some(BenchmarkRead {
        inputs,
        comparison_pair,
    })
}
