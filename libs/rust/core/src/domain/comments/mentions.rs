use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;

use sea_orm::DatabaseTransaction;
use serde_json::{Value, json};
use uuid::Uuid;

use super::super::knowledge_proposals::proposal_visible;
use super::super::stored::require_stored_id;
use super::record::OpenRecord;
use super::{CommentError, CommentRecordKind};
use crate::repository::{MemberRepository, PersonRepository};
use crate::{Allowance, CallContext, CallOperation, CallTarget, Caller, SpaceRole, Write};

const TOKEN_PREFIX: &str = "@{person:";
const UUID_LEN: usize = 36;
const HANDLE_LIMIT: usize = 63;

pub(super) struct ResolvedMentions {
    pub body: String,
    pub ids: Vec<Uuid>,
    eligible: HashSet<Uuid>,
}

struct Mention<'a> {
    text: &'a str,
    start: usize,
    person: Option<Uuid>,
}

pub(in crate::domain) fn decode_mentions(value: Option<&Value>) -> Result<Vec<Uuid>, CommentError> {
    Ok(value
        .map(|value| serde_json::from_value(value.clone()))
        .transpose()
        .map_err(anyhow::Error::from)?
        .unwrap_or_default())
}

pub(super) fn encode_mentions(ids: &[Uuid]) -> Option<Value> {
    (!ids.is_empty()).then(|| json!(ids))
}

pub(super) async fn resolve_mentions(
    tx: &DatabaseTransaction,
    open: &OpenRecord,
    body: String,
    prior: &[Uuid],
    comment_limit: usize,
) -> Result<ResolvedMentions, CommentError> {
    let count = body.chars().count();
    let stored_limit = comment_limit.saturating_mul(24);
    check_length(count, stored_limit, comment_limit)?;
    let tokens = scan(&body);
    let token_ids: HashSet<_> = tokens.iter().filter_map(|token| token.person).collect();
    if token_ids.is_empty() {
        check_length(count, comment_limit, comment_limit)?;
    }
    let tenant = open.key.tenant_id;
    let space = open.space.space.id;
    let members = MemberRepository::builder().connection(tx).build();
    let token_ids: Vec<_> = token_ids.into_iter().collect();
    let active = members
        .active_space_people_matching(tenant, space, &[], &token_ids)
        .await?;
    let mut names: HashMap<_, _> = active
        .iter()
        .map(|(id, name, _)| (*id, name.chars().count()))
        .collect();
    let prior: HashSet<_> = prior.iter().copied().collect();
    include_former_names(tx, tenant, &token_ids, &prior, &mut names).await?;
    let written = tokens.iter().fold(count, |written, token| {
        token
            .person
            .and_then(|id| names.get(&id))
            .map_or(written, |size| written - token.text.len() + 1 + size)
    });
    check_length(written, comment_limit, comment_limit)?;

    let handles: HashSet<_> = tokens
        .iter()
        .filter(|token| token.person.is_none())
        .map(|token| token.text[1..].to_ascii_lowercase())
        .collect();
    let handles: Vec<_> = handles.into_iter().collect();
    let matching = members
        .active_space_people_matching(tenant, space, &handles, &[])
        .await?;
    let roles: HashMap<_, _> = active
        .iter()
        .chain(&matching)
        .map(|(id, _, role)| (*id, role))
        .collect();
    let eligible = roles
        .into_iter()
        .filter_map(|(id, role)| proposal_recipient(open, role).then_some(id))
        .collect();
    let (body, ids) = rewrite(
        &body,
        tokens,
        &matching,
        (&names, &prior),
        (stored_limit, comment_limit),
    )?;
    Ok(ResolvedMentions {
        body,
        ids,
        eligible,
    })
}

pub(super) async fn recipient_ids(
    write: &Write<'_>,
    author: &Caller,
    open: &OpenRecord,
    resolved: &ResolvedMentions,
    (prior, version_id): (&[Uuid], Option<Uuid>),
) -> Result<Vec<Uuid>, CommentError> {
    let prior: HashSet<_> = prior.iter().copied().collect();
    let author_id = require_stored_id(author.person_id())?;
    let ids: Vec<_> = resolved
        .ids
        .iter()
        .copied()
        .filter(|id| *id != author_id && !prior.contains(id) && resolved.eligible.contains(id))
        .collect();
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let tx = write.transaction();
    let state = write.state();
    let identities = state
        .person_identities_in(tx, open.key.tenant_id, &ids)
        .await?;
    let candidates: Vec<_> = ids
        .iter()
        .filter_map(|id| {
            let (account, role) = identities.get(id)?;
            Some((
                *id,
                Caller::builder()
                    .person_id(id.to_string())
                    .account_id(Some(account.to_string()))
                    .tenant_id(author.tenant_id.clone())
                    .tenant_kind(author.tenant_kind)
                    .org_role(*role)
                    .agent(None)
                    .agent_sign_in_id(None)
                    .build(),
            ))
        })
        .collect();
    filter_by_policy(write, open, version_id, candidates).await
}

async fn filter_by_policy(
    write: &Write<'_>,
    open: &OpenRecord,
    version_id: Option<Uuid>,
    mut candidates: Vec<(Uuid, Caller)>,
) -> Result<Vec<Uuid>, CommentError> {
    let extra = match open.record.kind {
        CommentRecordKind::Entry if open.requires_history(version_id) => {
            Some("get_knowledge_history")
        }
        CommentRecordKind::Proposal if open.pending_proposal_rule_change.is_some() => {
            Some("list_knowledge_proposals")
        }
        _ => None,
    };
    let space = open.space.space.id.to_string();
    for op in ["list_comments", open.record.kind.read_operation()]
        .into_iter()
        .chain(extra)
    {
        if candidates.is_empty() {
            break;
        }
        let calls: Vec<_> = candidates
            .iter()
            .map(|(_, caller)| CallContext {
                caller,
                operation: CallOperation::Read(op),
                target: CallTarget::Space(&space),
                space: None,
                person_add: None,
                new_agent: false,
                host_kind: None,
            })
            .collect();
        let answers = write
            .state()
            .allow_caller_policy_batch(write.transaction(), &calls)
            .await?;
        let mut answers = answers.into_iter();
        candidates.retain(|_| answers.next() == Some(Allowance::Allowed));
    }
    Ok(candidates.into_iter().map(|(id, _)| id).collect())
}

fn proposal_recipient(open: &OpenRecord, role: &str) -> bool {
    open.pending_proposal_rule_change
        .is_none_or(|rule| SpaceRole::try_from(role).is_ok_and(|role| proposal_visible(role, rule)))
}

async fn include_former_names(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    ids: &[Uuid],
    prior: &HashSet<Uuid>,
    names: &mut HashMap<Uuid, usize>,
) -> Result<(), CommentError> {
    let ids: Vec<_> = ids
        .iter()
        .filter(|id| prior.contains(id) && !names.contains_key(id))
        .map(Uuid::to_string)
        .collect();
    let former = PersonRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&tenant.to_string(), &ids)
        .await?;
    names.extend(
        former
            .into_iter()
            .map(|person| (person.id, person.username.chars().count())),
    );
    Ok(())
}

fn check_length(actual: usize, ceiling: usize, limit: usize) -> Result<(), CommentError> {
    if actual > ceiling {
        return Err(CommentError::TooLong { actual, limit });
    }
    Ok(())
}

fn scan(body: &str) -> Vec<Mention<'_>> {
    let word = |ch: char| ch.is_alphanumeric() || ch == '_';
    body.match_indices('@')
        .filter_map(|(start, _)| {
            if body[..start]
                .chars()
                .next_back()
                .is_some_and(|ch| word(ch) || ch == '@')
            {
                return None;
            }
            let rest = &body[start..];
            if let Some(text) = rest.get(..TOKEN_PREFIX.len() + UUID_LEN + 1)
                && let Some(id) = text
                    .strip_prefix(TOKEN_PREFIX)
                    .and_then(|token| token.strip_suffix('}'))
                && let Ok(person) = Uuid::parse_str(id)
            {
                return Some(Mention {
                    text,
                    start,
                    person: Some(person),
                });
            }
            let length = rest[1..]
                .bytes()
                .take_while(|byte| byte.is_ascii_alphanumeric() || *byte == b'-')
                .count();
            let (text, tail) = rest.split_at(1 + length);
            if length == 0
                || length > HANDLE_LIMIT
                || text.starts_with("@-")
                || text.ends_with('-')
                || tail.chars().next().is_some_and(word)
                || tail
                    .strip_prefix('.')
                    .is_some_and(|after| after.starts_with(word))
            {
                return None;
            }
            Some(Mention {
                text,
                start,
                person: None,
            })
        })
        .collect()
}

pub(in crate::domain) fn expand_quote(body: &str, mentions: &HashMap<Uuid, String>) -> String {
    let mut rendered = String::new();
    let mut end = 0;
    for token in scan(body) {
        let Some(name) = token.person.and_then(|id| mentions.get(&id)) else {
            continue;
        };
        rendered.push_str(&body[end..token.start]);
        rendered.push('@');
        rendered.push_str(name);
        end = token.start + token.text.len();
    }
    rendered.push_str(&body[end..]);
    rendered
}

fn rewrite(
    body: &str,
    tokens: Vec<Mention<'_>>,
    handles: &[(Uuid, String, String)],
    (names, prior): (&HashMap<Uuid, usize>, &HashSet<Uuid>),
    (stored_limit, comment_limit): (usize, usize),
) -> Result<(String, Vec<Uuid>), CommentError> {
    let mut by_handle: HashMap<_, Vec<_>> = HashMap::new();
    for (id, name, _) in handles {
        by_handle
            .entry(name.to_ascii_lowercase())
            .or_default()
            .push((name.as_str(), *id));
    }
    let mut seen = BTreeSet::new();
    let mut ids = Vec::new();
    let mut stored = String::with_capacity(body.len());
    let mut end = 0;
    for token in tokens {
        let handle = &token.text[1..];
        let id = match token.person {
            Some(id) => (names.contains_key(&id) || prior.contains(&id)).then_some(id),
            None => by_handle
                .get(&handle.to_ascii_lowercase())
                .and_then(|users| {
                    if let [(_, id)] = users.as_slice() {
                        return Some(*id);
                    }
                    users
                        .iter()
                        .find_map(|(name, id)| (*name == handle).then_some(*id))
                }),
        };
        let Some(id) = id else { continue };
        stored.push_str(&body[end..token.start]);
        write!(stored, "{TOKEN_PREFIX}{id}}}").map_err(anyhow::Error::from)?;
        end = token.start + token.text.len();
        if seen.insert(id) {
            ids.push(id);
        }
    }
    stored.push_str(&body[end..]);
    check_length(stored.chars().count(), stored_limit, comment_limit)?;
    Ok((stored, ids))
}
