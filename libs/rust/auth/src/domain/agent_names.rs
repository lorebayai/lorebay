//! What a new agent name must pass. A stored name is never checked again.

use std::collections::HashSet;
use std::ops::RangeInclusive;

use lorebay_core::{active_person_names, fold_search_text};
use lorebay_types::is_id_shaped;
use sea_orm::{ConnectionTrait, DbErr};
use unicode_general_category::{GeneralCategory, get_general_category};
use unicode_normalization::UnicodeNormalization;
use uuid::Uuid;

use super::authorization::validate_agent_name;
use super::is_readable_name;
use crate::repository::agent::AgentRepository;

/// The sentence refusing `name` for a sponsor's agent, or `None` if the agent can take it.
pub(crate) async fn check_new_agent_name<C: ConnectionTrait>(
    connection: &C,
    (tenant, sponsor): (Uuid, Uuid),
    name: &str,
    vendor_name: &str,
) -> Result<Option<String>, DbErr> {
    if let Some(sentence) = refused_name_text(name) {
        return Ok(Some(sentence.to_owned()));
    }
    let key = compare_key(name);
    if key.is_empty() {
        return Ok(None);
    }
    let reserved: HashSet<String> = active_person_names(connection, &tenant.to_string())
        .await?
        .into_iter()
        .flat_map(|(name, username)| [compare_key(&name), compare_key(&username)])
        .chain([PRODUCT_KEY.to_owned()])
        .filter(|key| !key.is_empty())
        .collect();
    if !reserved.contains(&key) {
        return Ok(None);
    }
    let taken = AgentRepository::builder()
        .connection(connection)
        .build()
        .in_sponsor(tenant, sponsor)
        .await?
        .into_iter()
        .map(|agent| agent.name_key)
        .collect();
    let choose = match free_tool_name(vendor_name, &reserved, &taken) {
        Some(tool) => format!("Choose another name, such as \"{tool}\"."),
        None => "Choose a name that says what this agent is for.".to_owned(),
    };
    Ok(Some(format!(
        "An agent can't be named Lorebay or after a person. {choose}"
    )))
}

/// Why nobody's agent can take `name`, decided without reading anyone's name.
pub(crate) fn refused_name_text(name: &str) -> Option<&'static str> {
    if !is_readable_name(name) {
        Some(HIDDEN_CHARACTERS)
    } else if is_id_shaped(name.trim()) {
        Some(ID_SHAPE)
    } else {
        None
    }
}

const HIDDEN_CHARACTERS: &str =
    "An agent's name can't hold hidden characters or line breaks. Send it again without them.";
const ID_SHAPE: &str = "An agent's name can't look like an ID. Choose another name.";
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
    reserved: &HashSet<String>,
    taken: &HashSet<String>,
) -> Option<&'a str> {
    let tool = vendor_name.trim();
    let free = validate_agent_name(tool).is_ok()
        && refused_name_text(tool).is_none()
        && !tool.contains('"')
        && !reserved.contains(&compare_key(tool))
        && !taken.contains(&tool.to_lowercase());
    free.then_some(tool)
}
