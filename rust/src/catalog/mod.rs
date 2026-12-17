//! Typed, in-memory catalog state for routing-domain generations.

mod cache;
mod reads;
mod refresh;

pub use cache::{
    AccountCatalogOutcome, AccountCatalogUpdateResult, AccountFreshness, CacheSnapshot,
    CapabilityStatus, CatalogCacheError, EffectiveModelLimits, ModelCapabilities,
    ModelCatalogCache, ModelIdentity, ModelInput, ProtocolResolutionStatus, ProviderModelIdentity,
    ThinkingCapability,
};
pub(crate) use reads::read_catalog_models;
pub use refresh::{
    AccountCatalogFetch, CatalogModelEvent, CatalogRefreshError, CatalogRefreshResult,
    CatalogService, CatalogTransportObservation, ModelReappearance, RefreshOutcome,
};
