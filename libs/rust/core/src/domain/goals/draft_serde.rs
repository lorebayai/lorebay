use crate::entity::{space_goal_check, space_goal_term_check, space_goal_terms};
use sea_orm::prelude::{DateTimeWithTimeZone, Json};
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use uuid::Uuid;

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(remote = "space_goal_terms::Model")]
pub(super) struct Terms {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub goal_id: Uuid,
    pub version: i64,
    pub title: String,
    pub outcome: Json,
    pub constraints: Option<Json>,
    pub deadline: Option<String>,
    pub period: Option<String>,
    pub cadence: String,
    pub budget_amount: Option<f64>,
    pub budget_unit: Option<String>,
    pub budget_words: Option<Json>,
    pub gates: Json,
    pub reopened_from_achieved: bool,
    pub made_by_person_id: Uuid,
    pub decision_id: Option<Uuid>,
    pub edited: bool,
    pub takes_back_decision_id: Option<Uuid>,
    pub made_channel: String,
    pub made_at: DateTimeWithTimeZone,
    pub created_at: DateTimeWithTimeZone,
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(remote = "space_goal_term_check::Model")]
pub(super) struct Check {
    pub goal_id: Uuid,
    pub version: i64,
    pub check_id: Uuid,
    pub tenant_id: Uuid,
    pub position: i32,
    pub wording: Json,
    pub wording_version: i64,
    pub evidence_needed: Option<Json>,
    pub kind: String,
    pub target_name: Option<String>,
    pub target_unit: Option<String>,
    pub target_direction: Option<String>,
    pub target_baseline: Option<f64>,
    pub target_value: Option<f64>,
    pub decider_person_id: Option<Uuid>,
}

pub(super) mod checks {
    use super::*;
    use serde::{Deserializer, Serializer};
    #[derive(Serialize)]
    struct Ref<'a>(#[serde(with = "Check")] &'a space_goal_term_check::Model);
    #[derive(Deserialize)]
    struct Owned(#[serde(with = "Check")] space_goal_term_check::Model);
    pub fn serialize<S: Serializer>(
        rows: &[space_goal_term_check::Model],
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        rows.iter()
            .map(Ref)
            .collect::<Vec<_>>()
            .serialize(serializer)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Vec<space_goal_term_check::Model>, D::Error> {
        Ok(Vec::<Owned>::deserialize(deserializer)?
            .into_iter()
            .map(|row| row.0)
            .collect())
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(remote = "space_goal_check::Model")]
pub(super) struct Identity {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub goal_id: Uuid,
    pub number: i64,
    pub created_at: DateTimeWithTimeZone,
}

pub(super) mod identities {
    use super::*;
    use serde::{Deserializer, Serializer};
    #[derive(Serialize)]
    struct Ref<'a>(#[serde(with = "Identity")] &'a space_goal_check::Model);
    #[derive(Deserialize)]
    struct Owned(#[serde(with = "Identity")] space_goal_check::Model);
    pub fn serialize<S: Serializer>(
        rows: &[space_goal_check::Model],
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        rows.iter()
            .map(Ref)
            .collect::<Vec<_>>()
            .serialize(serializer)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Vec<space_goal_check::Model>, D::Error> {
        Ok(Vec::<Owned>::deserialize(deserializer)?
            .into_iter()
            .map(|row| row.0)
            .collect())
    }
}
