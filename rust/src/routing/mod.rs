//! Deterministic provider/account routing, fairness, and selection claims.

mod claim;
mod eligibility;
mod fairness;
mod router;
mod visibility;

pub use claim::{ClaimError, ClaimTransition, SelectionClaim, SelectionSnapshot};
pub use eligibility::{
    EligibilityPolicy, FairnessMode, FairnessScope, LocalQuotaMode, RoutingCandidate,
    RoutingExclusion, RoutingPlan, RoutingRequestFacts, ThinkingRequirement, epoch_seconds,
};
pub use fairness::{
    DeterministicFairnessRandom, FAIRNESS_KEY_HARD_CAP, FairnessDecision, FairnessKey,
    FairnessRandom, FairnessRotor,
};
pub use router::{DurableHealth, RoutingDecisionTrace, RoutingRouter};
pub(crate) use visibility::SharedVisibility;
