use sea_orm::{DatabaseTransaction, DbErr};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::repository::agent_sign_in::AgentSignInRepository;
use crate::repository::consent_hand_off::ConsentHandOffRepository;
use crate::repository::oauth_code::OauthCodeRepository;
use crate::repository::refresh_token_history::RefreshTokenHistoryRepository;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentEnding {
    pub at: i64,
    pub reason: String,
    pub actor: Option<Uuid>,
}

impl AgentEnding {
    pub(crate) fn new(at: i64, reason: &str, actor: Option<Uuid>) -> Self {
        Self {
            at,
            reason: reason.into(),
            actor,
        }
    }
}

pub(crate) async fn end_connections(
    transaction: &DatabaseTransaction,
    ids: &[Uuid],
    ending: AgentEnding,
) -> Result<u64, DbErr> {
    if ids.is_empty() {
        return Ok(0);
    }
    OauthCodeRepository::builder()
        .connection(transaction)
        .build()
        .delete_by_agent_sign_ins(ids)
        .await?;
    RefreshTokenHistoryRepository::builder()
        .connection(transaction)
        .build()
        .delete_by_agent_sign_ins(ids)
        .await?;
    ConsentHandOffRepository::builder()
        .connection(transaction)
        .build()
        .cancel_connections(ids, ending.at)
        .await?;
    AgentSignInRepository::builder()
        .connection(transaction)
        .build()
        .end_by_ids(ids, ending)
        .await
}
