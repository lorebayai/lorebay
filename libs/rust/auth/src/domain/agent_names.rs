//! What a new agent name must pass. A stored name is never checked again.

use std::collections::HashSet;
use std::ops::RangeInclusive;

use lorebay_core::{active_person_names, fold_search_text};
use lorebay_messages::{Message, Value as MessageValue, message};
use lorebay_types::is_id_shaped;
use sea_orm::{ConnectionTrait, DbErr};
use unicode_general_category::{GeneralCategory, get_general_category};
use unicode_normalization::UnicodeNormalization;
use unicode_security::{MixedScript, skeleton};
use uuid::Uuid;

use super::authorization::validate_agent_name;
use super::is_readable_name;
use crate::messages;
use crate::repository::agent::AgentRepository;

/// The sentence refusing `name` for a sponsor's agent, or `None` if the agent can take it.
pub(crate) async fn check_new_agent_name<C: ConnectionTrait>(
    connection: &C,
    (tenant, sponsor): (Uuid, Uuid),
    name: &str,
    vendor_name: &str,
) -> Result<Option<Message>, DbErr> {
    if let Some(sentence) = refused_name_text(name) {
        return Ok(Some(sentence));
    }
    let key = compare_key(name);
    if key.is_empty() {
        return Ok(None);
    }
    let people = person_name_keys(connection, tenant).await?;
    if !is_reserved(&key, &people) {
        return Ok(looks_like_person(&key, &people)
            .then(|| message!(messages, "auth-validation-failed-agent-name-confusable")));
    }
    let taken = sponsor_name_keys(connection, tenant, sponsor).await?;
    Ok(Some(match free_tool_name(vendor_name, &people, &taken) {
        Some(tool) => message!(
            messages,
            "auth-validation-failed-agent-name-reserved-tool",
            tool = MessageValue::Text(tool.to_owned())
        ),
        None => message!(messages, "auth-validation-failed-agent-name-reserved"),
    }))
}

/// Picks the sign-in's tool name when valid, unreserved, and not held by another tool,
/// else `fallback`. Returns `Err` with the names that collided with another tool.
pub(crate) async fn choose_default_agent_name<C: ConnectionTrait>(
    connection: &C,
    (tenant, vendor_name, fallback): (Uuid, &str, &str),
    other_vendor_keys: &HashSet<String>,
) -> Result<Result<String, Vec<String>>, DbErr> {
    let people = person_name_keys(connection, tenant).await?;
    let mut seen = HashSet::new();
    let mut collided = Vec::new();
    for candidate in [vendor_name.trim(), fallback.trim()] {
        let key = candidate.to_lowercase();
        if !seen.insert(key.clone()) || !usable_default_name(candidate, &people) {
            continue;
        }
        if other_vendor_keys.contains(&key) {
            collided.push(candidate.to_owned());
            continue;
        }
        return Ok(Ok(candidate.to_owned()));
    }
    Ok(Err(collided))
}

async fn person_name_keys<C: ConnectionTrait>(
    connection: &C,
    tenant: Uuid,
) -> Result<HashSet<String>, DbErr> {
    Ok(active_person_names(connection, &tenant.to_string())
        .await?
        .into_iter()
        .flat_map(|(name, username)| [compare_key(&name), compare_key(&username)])
        .filter(|key| !key.is_empty())
        .collect())
}

async fn sponsor_name_keys<C: ConnectionTrait>(
    connection: &C,
    tenant: Uuid,
    sponsor: Uuid,
) -> Result<HashSet<String>, DbErr> {
    Ok(AgentRepository::builder()
        .connection(connection)
        .build()
        .in_sponsor(tenant, sponsor)
        .await?
        .into_iter()
        .map(|agent| agent.name_key)
        .collect())
}

fn usable_default_name(name: &str, people: &HashSet<String>) -> bool {
    let key = compare_key(name);
    validate_agent_name(name).is_ok()
        && refused_name_text(name).is_none()
        && !name.contains('"')
        && !is_reserved(&key, people)
        && !looks_like_person(&key, people)
}

fn is_reserved(key: &str, people: &HashSet<String>) -> bool {
    key == PRODUCT_KEY || people.contains(key)
}

fn looks_like_person(key: &str, people: &HashSet<String>) -> bool {
    if key.is_single_script() {
        return false;
    }
    let candidate: Vec<_> = skeleton(key).collect();
    people
        .iter()
        .any(|person| skeleton(person).eq(candidate.iter().copied()))
}

/// Why nobody's agent can take `name`, decided without reading anyone's name.
pub(crate) fn refused_name_text(name: &str) -> Option<Message> {
    if !is_readable_name(name) {
        Some(message!(
            messages,
            "auth-validation-failed-agent-name-hidden"
        ))
    } else if is_id_shaped(name.trim()) {
        Some(message!(
            messages,
            "auth-validation-failed-agent-name-id-shape"
        ))
    } else {
        None
    }
}

const PRODUCT_KEY: &str = "lorebay";
// Marks and fillers that show nothing, yet count as parts of a word.
const UNSEEN: [RangeInclusive<char>; 5] = [
    '\u{34f}'..='\u{34f}',
    '\u{115f}'..='\u{1160}',
    '\u{17b4}'..='\u{17b5}',
    '\u{180b}'..='\u{180f}',
    '\u{e0100}'..='\u{e01ef}',
];

// Two names with one key read as the same name. Symbols go first, so `™` never becomes letters.
fn compare_key(name: &str) -> String {
    let words: String = name.chars().filter(|&c| !is_symbol(c)).collect();
    fold_search_text(&words)
        .chars()
        .filter(|&c| is_word_part(c))
        .nfc()
        .collect()
}

fn is_symbol(character: char) -> bool {
    matches!(
        get_general_category(character),
        GeneralCategory::CurrencySymbol
            | GeneralCategory::LetterNumber
            | GeneralCategory::MathSymbol
            | GeneralCategory::ModifierSymbol
            | GeneralCategory::OtherNumber
            | GeneralCategory::OtherSymbol
    )
}

fn is_word_part(character: char) -> bool {
    matches!(
        get_general_category(character),
        GeneralCategory::DecimalNumber
            | GeneralCategory::LowercaseLetter
            | GeneralCategory::ModifierLetter
            | GeneralCategory::NonspacingMark
            | GeneralCategory::OtherLetter
            | GeneralCategory::SpacingMark
            | GeneralCategory::TitlecaseLetter
            | GeneralCategory::UppercaseLetter
    ) && !UNSEEN.iter().any(|range| range.contains(&character))
}

// The tool's own name, if the sponsor's new agent can take it. A number is never added to it.
fn free_tool_name<'a>(
    vendor_name: &'a str,
    people: &HashSet<String>,
    taken: &HashSet<String>,
) -> Option<&'a str> {
    let tool = vendor_name.trim();
    let free = usable_default_name(tool, people) && !taken.contains(&tool.to_lowercase());
    free.then_some(tool)
}
