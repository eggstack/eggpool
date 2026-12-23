//! Deterministic provider/account routing, fairness, and selection claims.

mod capacity;
mod claim;
mod eligibility;
mod fairness;
mod router;
mod visibility;

pub use capacity::{
    CapacityAcquire, CapacityKeyMetrics, CapacityLease, CapacityOverflow, CapacityRegistry,
    CapacityWait, CapacityWaitOutcome,
};
pub use claim::{ClaimError, ClaimTransition, SelectionClaim, SelectionSnapshot};
pub use eligibility::{
    EligibilityPolicy, FairnessMode, FairnessScope, LocalQuotaMode, RoutingCandidate,
    RoutingExclusion, RoutingPlan, RoutingRequestFacts, ThinkingRequirement, epoch_seconds,
};
pub use fairness::{
    DeterministicFairnessRandom, FAIRNESS_KEY_HARD_CAP, FairnessDecision, FairnessKey,
    FairnessRandom, FairnessRotor,
};
pub use router::{
    CapacityWaitResolution, DurableHealth, RoutingDecisionTrace, RoutingRouter, SelectionOutcome,
};
pub(crate) use visibility::SharedVisibility;
