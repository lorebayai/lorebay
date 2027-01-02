use lorebay_http::ApiTime;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::{GoalAgent, GoalHealthReason, GoalHealthValue, NewRoundUsed, SpendInput};
use crate::domain::comments::PersonRef;

/// One periodic report from the agent pursuing a goal.
#[derive(Clone, Debug, Default, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(default, deny_unknown_fields)]
pub struct NewGoalUpdate {
    /// A one-line summary, at most 200 characters by default; a server may set another. Required by Core.
    #[schema(required = true)]
    pub headline: Option<String>,
    /// The agent's stated on_track, at_risk or off_track health; required by Core.
    #[schema(required = true)]
    pub health: Option<GoalHealthValue>,
    /// What the agent plans to do.
    pub plan: Option<String>,
    /// Checks verified in this update, with the agent's words.
    pub verified: Vec<GoalUpdateVerification>,
    /// What remains to be done.
    pub remaining: Option<String>,
    /// The next useful step.
    pub next: Option<String>,
    /// Delivered result versions, linked without copying their contents.
    pub results: Vec<NewRoundUsed>,
    /// The agent reports done; this never achieves the goal.
    pub done: bool,
    /// A one-line reason for stopping; ends the pursuit.
    pub stopped: Option<String>,
    /// The agent's cumulative spend on this goal.
    pub spend: Option<SpendInput>,
}

/// One check and the update's verification text.
#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct GoalUpdateVerification {
    /// A current check key or ID; reads return the stable ID.
    pub check: String,
    /// What the agent verified.
    pub text: String,
}

/// Work recorded since the previous goal update, or this activation.
#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalUpdateCounts {
    /// Delivered result versions.
    pub results: u64,
    /// Tasks that ended done, failed or canceled.
    pub tasks_ended: u64,
    /// Check findings recorded.
    pub findings: u64,
    /// Rounds recorded.
    pub rounds: u64,
}

/// The answer stored with an update and repeated unchanged for a keyed retry.
#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RecordedGoalUpdate {
    /// The update's stable ID.
    #[schema(value_type=String,format="uuid")]
    pub id: Uuid,
    /// The update period's number.
    pub period: i64,
    /// Work since the previous update.
    pub counts: GoalUpdateCounts,
    /// Rules that fired over the agent's stated health.
    pub fired: Vec<GoalHealthReason>,
    /// When the next update falls due, or null without a pursuer.
    pub next_update_due: Option<ApiTime>,
    /// The next step for the current pursuer, when a suggestion needs reading back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub next: Option<String>,
}

/// A goal update as recorded, with its linked work and attribution.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalUpdate {
    /// The update's stable ID.
    #[schema(value_type=String,format="uuid")]
    pub id: Uuid,
    /// The one-line summary.
    pub headline: String,
    /// The agent's stated health.
    pub health: GoalHealthValue,
    /// The pursuing agent who wrote it.
    pub agent: GoalAgent,
    /// The person sponsoring the author.
    pub sponsor: PersonRef,
    /// What the agent plans to do.
    pub plan: Option<String>,
    /// Checks and verification words.
    pub verified: Vec<GoalUpdateVerification>,
    /// What remains to be done.
    pub remaining: Option<String>,
    /// The next useful step.
    pub next: Option<String>,
    /// Delivered result versions linked to this update.
    pub results: Vec<NewRoundUsed>,
    /// Whether the author reported done.
    pub done: bool,
    /// The reason the author stopped, or null.
    pub stopped: Option<String>,
    /// The associated cumulative spend report, or null.
    #[schema(value_type=Option<String>,format="uuid")]
    pub spend_report_id: Option<Uuid>,
    /// When this update was recorded.
    pub at: ApiTime,
    /// How long ago this update was recorded.
    pub age: String,
    /// When the next update falls due, or null without a pursuer.
    pub next_update_due: Option<ApiTime>,
    /// Whether an update has since been missed.
    pub missing: bool,
    /// Independent-pass checks at the time of this update.
    pub checks_passed: usize,
    /// Total checks in force at the time of this update.
    pub checks_total: usize,
    /// A readable report line, including checked evidence when done.
    pub words: String,
}
