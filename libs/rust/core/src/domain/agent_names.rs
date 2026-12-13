use std::collections::HashMap;

use sea_orm::{ConnectionTrait, DbErr};
use uuid::Uuid;

use crate::repository::MemberRepository;

pub(super) async fn agent_names(
    connection: &impl ConnectionTrait,
    spaces: &[Uuid],
) -> Result<HashMap<Uuid, String>, DbErr> {
    Ok(MemberRepository::builder()
        .connection(connection)
        .build()
        .agents_in_spaces(spaces)
        .await?
        .into_iter()
        .filter_map(|row| row.agent_id.zip(row.agent_name))
        .collect())
}

pub(super) fn agent_name(names: &HashMap<Uuid, String>, id: Uuid) -> Result<String, DbErr> {
    names
        .get(&id)
        .cloned()
        .ok_or_else(|| DbErr::Type("Missing agent membership display name".into()))
}
