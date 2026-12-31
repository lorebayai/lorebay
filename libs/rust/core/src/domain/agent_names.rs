use std::collections::{BTreeSet, HashMap};

use lorebay_messages::{Value as MessageValue, message};
use sea_orm::{ConnectionTrait, DbErr};
use uuid::Uuid;

use super::people::people_names;
use super::stored::stored_id;
use crate::messages;
use crate::repository::MemberRepository;
use crate::{ActorChannel, Caller};

pub(super) fn qualified_token_name(token: &str, person: &str) -> String {
    message!(
        messages,
        "goal-token-source",
        token = MessageValue::Text(token.to_owned()),
        person = MessageValue::Text(person.to_owned())
    )
    .english()
}

/// Names an agent to a reader, adding the agent's person when they differ.
pub fn qualified_agent_name(agent: &str, person: Option<&str>) -> String {
    match person {
        Some(person) => format!("{person}'s {agent}"),
        None => agent.to_owned(),
    }
}

/// Formats a person's display name, marking a former organization member from the catalog.
pub(in crate::domain) fn former_person_name(name: &str, former: bool) -> String {
    if former {
        message!(
            messages,
            "core-feed-former-member",
            name = MessageValue::Text(name.to_owned())
        )
        .english()
    } else {
        name.to_owned()
    }
}

pub(super) async fn stored_agent_names(
    connection: &impl ConnectionTrait,
    tenant: &str,
    spaces: &[Uuid],
) -> Result<HashMap<Uuid, String>, DbErr> {
    agent_names_for(connection, tenant, spaces, "").await
}

pub(super) fn matches_agent_query(
    bare: &str,
    reader_form: Option<&str>,
    query_lower: &str,
) -> bool {
    bare.to_lowercase() == query_lower
        || reader_form.is_some_and(|form| form.to_lowercase() == query_lower)
}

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

pub(super) async fn agent_names_for(
    connection: &impl ConnectionTrait,
    tenant: &str,
    spaces: &[Uuid],
    reader_person: &str,
) -> Result<HashMap<Uuid, String>, DbErr> {
    let reader = stored_id(reader_person);
    let rows = MemberRepository::builder()
        .connection(connection)
        .build()
        .agents_in_spaces(spaces)
        .await?;
    let others: BTreeSet<String> = rows
        .iter()
        .filter(|row| row.agent_id.is_some() && row.agent_name.is_some())
        .filter(|row| Some(row.account_id) != reader)
        .map(|row| row.account_id.to_string())
        .collect();
    let people = if others.is_empty() {
        HashMap::new()
    } else {
        let ids: Vec<String> = others.into_iter().collect();
        people_names(connection, tenant, &ids).await?
    };
    Ok(rows
        .into_iter()
        .filter_map(|row| {
            let id = row.agent_id?;
            let name = row.agent_name?;
            let person = (Some(row.account_id) != reader)
                .then(|| people.get(&row.account_id.to_string()).map(String::as_str))
                .flatten();
            Some((id, qualified_agent_name(&name, person)))
        })
        .collect())
}

pub(super) fn qualifies_for_caller(caller: &Caller) -> bool {
    caller.is_agent() || caller.channel == Some(ActorChannel::Cli)
}

pub(super) async fn agent_names_for_caller(
    connection: &impl ConnectionTrait,
    spaces: &[Uuid],
    caller: &Caller,
) -> Result<HashMap<Uuid, String>, DbErr> {
    if qualifies_for_caller(caller) {
        agent_names_for(connection, &caller.tenant_id, spaces, caller.person_id()).await
    } else {
        agent_names(connection, spaces).await
    }
}

pub(super) async fn agent_names_for_reader(
    connection: &impl ConnectionTrait,
    spaces: &[Uuid],
    caller: Option<&Caller>,
) -> Result<HashMap<Uuid, String>, DbErr> {
    match caller {
        Some(caller) => agent_names_for_caller(connection, spaces, caller).await,
        None => agent_names(connection, spaces).await,
    }
}

/// Resolves agent names keyed by `(space_id, agent_id)` so a removed row in another space never overwrites a live name.
pub(super) async fn agent_names_by_space(
    connection: &impl ConnectionTrait,
    tenant: &str,
    spaces: &[Uuid],
    caller: Option<&Caller>,
) -> Result<HashMap<(Uuid, Uuid), String>, DbErr> {
    let rows = MemberRepository::builder()
        .connection(connection)
        .build()
        .agents_in_spaces(spaces)
        .await?;
    let qualify = caller.filter(|caller| qualifies_for_caller(caller));
    let reader = qualify.and_then(|caller| stored_id(caller.person_id()));
    let people = if qualify.is_some() {
        let others: BTreeSet<String> = rows
            .iter()
            .filter(|row| row.agent_id.is_some() && row.agent_name.is_some())
            .filter(|row| Some(row.account_id) != reader)
            .map(|row| row.account_id.to_string())
            .collect();
        if others.is_empty() {
            HashMap::new()
        } else {
            let ids: Vec<String> = others.into_iter().collect();
            people_names(connection, tenant, &ids).await?
        }
    } else {
        HashMap::new()
    };
    Ok(rows
        .into_iter()
        .filter_map(|row| {
            let id = row.agent_id?;
            let name = row.agent_name?;
            let person = (qualify.is_some() && Some(row.account_id) != reader)
                .then(|| people.get(&row.account_id.to_string()).map(String::as_str))
                .flatten();
            Some(((row.space_id, id), qualified_agent_name(&name, person)))
        })
        .collect())
}

pub(super) fn agent_name(names: &HashMap<Uuid, String>, id: Uuid) -> Result<String, DbErr> {
    names
        .get(&id)
        .cloned()
        .ok_or_else(|| DbErr::Type("Missing agent membership display name".into()))
}
