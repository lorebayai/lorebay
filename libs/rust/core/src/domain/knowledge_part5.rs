use std::collections::BTreeMap;

use lorebay_types::Secret;
use sea_orm::DatabaseTransaction;
use sea_orm::prelude::DateTimeWithTimeZone;
use serde::Serialize;
use typed_builder::TypedBuilder;

use crate::operation::OperationAccess;
use crate::repository::{KnowledgeRepository, MemberRepository};
use crate::{CallTarget, Caller, LibraryState, space_of_target};

use super::agent_waiting::SESSION_START_OPERATION;
use super::key::{KeyKind, format_key};
use super::knowledge::display_name_or_derived;
use super::knowledge_input::derive_knowledge_display_name;
use super::personal_context::{PersonalContextDelivery, encode_personal_context_json_string};
use super::space_access::{READ_ROLES, check_space};
use super::stored::stored_id;
use super::{KnowledgeError, SpaceIdentity};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SessionRule {
    pub id: String,
    pub key: String,
    pub path: String,
    pub name: String,
    pub summary: String,
    pub content: String,
    pub ending: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum KnowledgeMapItem {
    Entry {
        path: String,
        name: String,
        summary: String,
        rule: bool,
    },
    Folder {
        path: String,
        name: String,
        count: usize,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KnowledgeMap {
    pub items: Vec<KnowledgeMapItem>,
    pub more: usize,
    pub more_line: Option<String>,
    pub text: String,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SpacePart5 {
    pub space: SpaceIdentity,
    #[serde(skip_serializing)]
    #[builder(default = None)]
    pub admitted_at: Option<DateTimeWithTimeZone>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub space_id: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub space_instruction: Option<String>,
    pub rules: Vec<SessionRule>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub personal_context: Option<PersonalContextDelivery>,
    pub map: KnowledgeMap,
    pub text: Secret<String>,
}

/// Reads part 5 (live Rules in path order and the 200-line collapsed Knowledge map) for a space.
pub async fn read_space_knowledge_part5(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
) -> Result<SpacePart5, KnowledgeError> {
    state
        .run_read(
            caller,
            SESSION_START_OPERATION,
            CallTarget::Space(space),
            async |handle| {
                let authorized =
                    check_space(OperationAccess::Read(handle), caller, space, READ_ROLES).await?;
                let space_id = authorized.space.id.to_string();
                let admitted_at = authorized.admitted_at;
                let (rules, map) =
                    read_part5_rules_and_map(handle.transaction(), &space_id).await?;
                let text = Secret::from(render_part5_text(None, &rules, None, &map));
                Ok(SpacePart5 {
                    space: SpaceIdentity::from(authorized),
                    admitted_at,
                    space_id: None,
                    space_instruction: None,
                    rules,
                    personal_context: None,
                    map,
                    text,
                })
            },
        )
        .await
}

pub(super) async fn build_space_part5_in_transaction(
    transaction: &DatabaseTransaction,
    space: SpaceIdentity,
    personal_context: Option<PersonalContextDelivery>,
) -> Result<SpacePart5, KnowledgeError> {
    let (rules, map) = read_part5_rules_and_map(transaction, &space.id).await?;
    let instruction = format!(
        "You are working in {}. Stop using Personal context from any other space.",
        space.name
    );
    let text = Secret::from(render_part5_text(
        Some(&instruction),
        &rules,
        personal_context.as_ref(),
        &map,
    ));
    Ok(SpacePart5 {
        space_id: Some(space.id.clone()),
        space_instruction: Some(instruction),
        space,
        admitted_at: None,
        rules,
        personal_context,
        map,
        text,
    })
}

async fn read_part5_rules_and_map(
    transaction: &DatabaseTransaction,
    space_id: &str,
) -> Result<(Vec<SessionRule>, KnowledgeMap), KnowledgeError> {
    let repository = KnowledgeRepository::builder()
        .connection(transaction)
        .build();
    let rule_rows = repository.rules_full(space_id).await?;
    let map_rows = repository.map_entries(space_id).await?;
    let rules = rule_rows
        .into_iter()
        .map(|row| SessionRule {
            id: row.id.to_string(),
            key: format_key(KeyKind::Knowledge, row.number),
            name: display_name_or_derived(&row.path, row.display_name.as_deref()),
            path: row.path,
            summary: row.summary,
            content: row.content,
            ending: RULE_AGENT_ENDING.to_owned(),
        })
        .collect::<Vec<_>>();
    let entries = map_rows
        .into_iter()
        .map(|row| MapEntryInput {
            path: row.path,
            display_name: row.display_name,
            summary: row.summary,
            rule: row.rule,
        })
        .collect::<Vec<_>>();
    Ok((rules, build_knowledge_map(&entries, MAP_LINE_LIMIT)))
}

/// Checks in one lock-free read transaction whether a target belongs to an active space whose current admission Part 5 the session has not yet received.
pub async fn check_unreceived_agent_target_space(
    state: &LibraryState,
    caller: &Caller,
    session: Option<&str>,
    target: CallTarget<'_>,
) -> anyhow::Result<Option<(String, DateTimeWithTimeZone)>> {
    let Some(agent_id) = caller.agent_id() else {
        return Ok(None);
    };
    state
        .run_server_read(async |handle| {
            let Some(space) = space_of_target(handle.transaction(), caller, target).await? else {
                return Ok(None);
            };
            let Some(space_id) = stored_id(&space.id) else {
                return Ok(None);
            };
            let Some(member) = MemberRepository::builder()
                .connection(handle.transaction())
                .build()
                .by_agent(space_id, agent_id)
                .await?
            else {
                return Ok(None);
            };
            if member.state != "active" || member.account_id.to_string() != caller.person_id {
                return Ok(None);
            }
            let Some(admitted_at) = member.admitted_at else {
                return Ok(None);
            };
            let received = state
                .has_session_space_received_in_transaction(
                    handle.transaction(),
                    caller,
                    session,
                    (&space.id, admitted_at),
                )
                .await?;
            Ok((!received).then_some((space.id, admitted_at)))
        })
        .await
}

const MAP_LINE_LIMIT: usize = 200;
const RULE_AGENT_ENDING: &str = "Follow this Rule. When it conflicts with what a person asks you, ask that person before acting.";

#[derive(Clone, Debug, PartialEq, Eq)]
struct MapEntryInput {
    path: String,
    display_name: Option<String>,
    summary: String,
    rule: bool,
}

/// Builds the Knowledge map with top-level folder lines and deepest-first collapse under `line_limit`.
fn build_knowledge_map(entries: &[MapEntryInput], line_limit: usize) -> KnowledgeMap {
    if entries.is_empty() {
        return KnowledgeMap {
            items: Vec::new(),
            more: 0,
            more_line: None,
            text: String::new(),
        };
    }
    let tree = collect_map_tree(entries);
    let expanded = render_expanded_items(&tree);
    let expanded_text = render_map_text(&expanded, None);
    if rendered_line_count(&expanded_text) <= line_limit {
        return KnowledgeMap {
            items: expanded,
            more: 0,
            more_line: None,
            text: expanded_text,
        };
    }
    let mut top_items = render_top_level_items(&tree);
    let top_text = render_map_text(&top_items, None);
    if rendered_line_count(&top_text) <= line_limit {
        return KnowledgeMap {
            items: top_items,
            more: 0,
            more_line: None,
            text: top_text,
        };
    }
    let kept = fit_item_count(&top_items, line_limit.saturating_sub(1));
    let more = top_items.len() - kept;
    top_items.truncate(kept);
    let more_line = format!(
        "{more} {} · list the root folder",
        if more == 1 {
            "more entry"
        } else {
            "more entries"
        }
    );
    let text = render_map_text(&top_items, Some(&more_line));
    KnowledgeMap {
        items: top_items,
        more,
        more_line: Some(more_line),
        text,
    }
}

/// Renders part 5 words: space switch instruction, Rules in path order, private Personal context, then map.
pub(super) fn render_part5_text(
    space_instruction: Option<&str>,
    rules: &[SessionRule],
    personal_context: Option<&PersonalContextDelivery>,
    map: &KnowledgeMap,
) -> String {
    let mut sections = Vec::with_capacity(
        usize::from(space_instruction.is_some())
            + rules.len()
            + usize::from(personal_context.is_some())
            + usize::from(!map.text.is_empty()),
    );
    if let Some(instruction) = space_instruction {
        sections.push(instruction.to_owned());
    }
    for rule in rules {
        sections.push(format!(
            "{} ({}) — {}\n\n{}\n\n{}",
            rule.path, rule.key, rule.summary, rule.content, rule.ending
        ));
    }
    if let Some(context) = personal_context {
        sections.push(format!(
            "{}\n{}\n{}",
            context.heading,
            encode_personal_context_json_string(context.text.expose()),
            context.guidance
        ));
    }
    if !map.text.is_empty() {
        sections.push(map.text.clone());
    }
    sections.join("\n\n")
}

enum TopNode<'a> {
    Entry(&'a MapEntryInput),
    Folder(FolderNode<'a>),
}

struct FolderNode<'a> {
    path: String,
    name: String,
    count: usize,
    children: BTreeMap<String, ChildNode<'a>>,
}

enum ChildNode<'a> {
    Entry(&'a MapEntryInput),
    Subfolder {
        path: String,
        name: String,
        count: usize,
    },
}

fn collect_map_tree<'a>(entries: &'a [MapEntryInput]) -> BTreeMap<String, TopNode<'a>> {
    let mut ordered = entries.iter().collect::<Vec<_>>();
    ordered.sort_by_key(|entry| entry.path.to_lowercase());
    let mut tree = BTreeMap::new();
    for entry in ordered {
        let lower = entry.path.to_lowercase();
        let Some((first, rest)) = entry.path.split_once('/') else {
            tree.insert(lower, TopNode::Entry(entry));
            continue;
        };
        let top_key = format!("{}/", first.to_lowercase());
        let TopNode::Folder(folder) = tree.entry(top_key).or_insert_with(|| {
            TopNode::Folder(FolderNode {
                path: format!("{first}/"),
                name: derive_knowledge_display_name(first),
                count: 0,
                children: BTreeMap::new(),
            })
        }) else {
            continue;
        };
        folder.count += 1;
        insert_folder_child(folder, entry, first, rest, &lower);
    }
    tree
}

fn insert_folder_child<'a>(
    folder: &mut FolderNode<'a>,
    entry: &'a MapEntryInput,
    first: &str,
    rest: &str,
    lower: &str,
) {
    let Some((second, _)) = rest.split_once('/') else {
        folder
            .children
            .insert(lower.to_owned(), ChildNode::Entry(entry));
        return;
    };
    let sub_key = format!("{}/{}/", first.to_lowercase(), second.to_lowercase());
    let child = folder
        .children
        .entry(sub_key)
        .or_insert_with(|| ChildNode::Subfolder {
            path: format!("{first}/{second}/"),
            name: derive_knowledge_display_name(second),
            count: 0,
        });
    if let ChildNode::Subfolder { count, .. } = child {
        *count += 1;
    }
}

fn render_expanded_items(tree: &BTreeMap<String, TopNode<'_>>) -> Vec<KnowledgeMapItem> {
    let mut items = Vec::new();
    for node in tree.values() {
        match node {
            TopNode::Entry(entry) => items.push(entry_item(entry)),
            TopNode::Folder(folder) => {
                items.push(KnowledgeMapItem::Folder {
                    path: folder.path.clone(),
                    name: folder.name.clone(),
                    count: folder.count,
                });
                for child in folder.children.values() {
                    items.push(match child {
                        ChildNode::Entry(entry) => entry_item(entry),
                        ChildNode::Subfolder { path, name, count } => KnowledgeMapItem::Folder {
                            path: path.clone(),
                            name: name.clone(),
                            count: *count,
                        },
                    });
                }
            }
        }
    }
    items
}

fn render_top_level_items(tree: &BTreeMap<String, TopNode<'_>>) -> Vec<KnowledgeMapItem> {
    tree.values()
        .map(|node| match node {
            TopNode::Entry(entry) => entry_item(entry),
            TopNode::Folder(folder) => KnowledgeMapItem::Folder {
                path: folder.path.clone(),
                name: folder.name.clone(),
                count: folder.count,
            },
        })
        .collect()
}

fn entry_item(entry: &MapEntryInput) -> KnowledgeMapItem {
    KnowledgeMapItem::Entry {
        path: entry.path.clone(),
        name: display_name_or_derived(&entry.path, entry.display_name.as_deref()),
        summary: entry.summary.clone(),
        rule: entry.rule,
    }
}

fn single_line_summary(summary: &str) -> String {
    summary
        .split(['\r', '\n', '\u{0085}', '\u{2028}', '\u{2029}'])
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn rendered_line_count(text: &str) -> usize {
    if text.is_empty() {
        0
    } else {
        text.split('\n').count()
    }
}

fn fit_item_count(items: &[KnowledgeMapItem], max_lines: usize) -> usize {
    let mut used = 0;
    let mut count = 0;
    for item in items {
        let lines = rendered_line_count(&render_map_line(item));
        if used + lines > max_lines {
            break;
        }
        used += lines;
        count += 1;
    }
    count
}

fn render_map_line(item: &KnowledgeMapItem) -> String {
    match item {
        KnowledgeMapItem::Entry { path, summary, .. } => {
            format!("{path} — {}", single_line_summary(summary))
        }
        KnowledgeMapItem::Folder { path, name, count } => format!(
            "{path} · {name} · {count} {}",
            if *count == 1 { "entry" } else { "entries" }
        ),
    }
}

fn render_map_text(items: &[KnowledgeMapItem], more_line: Option<&str>) -> String {
    let mut lines = items.iter().map(render_map_line).collect::<Vec<_>>();
    if let Some(more_line) = more_line {
        lines.push(more_line.to_owned());
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use std::iter::once;

    use super::*;

    struct MapCase {
        name: &'static str,
        entries: Vec<MapEntryInput>,
        expected_lines: Vec<String>,
        expected_more: usize,
        expected_more_line: Option<&'static str>,
    }

    fn entry(path: &str, summary: &str) -> MapEntryInput {
        MapEntryInput {
            path: path.to_owned(),
            display_name: None,
            summary: summary.to_owned(),
            rule: false,
        }
    }

    fn case(
        name: &'static str,
        entries: Vec<MapEntryInput>,
        expected_lines: Vec<String>,
        expected_more: usize,
        expected_more_line: Option<&'static str>,
    ) -> MapCase {
        MapCase {
            name,
            entries,
            expected_lines,
            expected_more,
            expected_more_line,
        }
    }

    fn numbered_entries(prefix: &str, count: usize, summary: &str) -> Vec<MapEntryInput> {
        (0..count)
            .map(|index| entry(&format!("{prefix}{index:03}"), summary))
            .collect()
    }

    fn map_cases() -> Vec<MapCase> {
        vec![
            case("empty space", Vec::new(), Vec::new(), 0, None),
            case(
                "top-level entries and folders with depth-2 counts",
                vec![
                    entry("pricing/enterprise/tiers", "Enterprise tiers"),
                    entry("overview", "Space overview"),
                    entry("pricing/discounts", "Max discounts"),
                    entry("ops/single-doc", "Only doc"),
                ],
                vec![
                    "ops/ · Ops · 1 entry".into(),
                    "ops/single-doc — Only doc".into(),
                    "overview — Space overview".into(),
                    "pricing/ · Pricing · 2 entries".into(),
                    "pricing/discounts — Max discounts".into(),
                    "pricing/enterprise/ · Enterprise · 1 entry".into(),
                ],
                0,
                None,
            ),
            case(
                "exact 200 expanded lines stays expanded",
                numbered_entries("f/item-", 199, "Summary"),
                once("f/ · F · 199 entries".to_owned())
                    .chain((0..199).map(|index| format!("f/item-{index:03} — Summary")))
                    .collect(),
                0,
                None,
            ),
            case(
                "201 expanded lines collapses to top-level lines",
                numbered_entries("f/item-", 200, "Summary"),
                vec!["f/ · F · 200 entries".into()],
                0,
                None,
            ),
            case(
                "200 top-level items keeps all without footer",
                numbered_entries("doc-", 200, "Summary"),
                (0..200)
                    .map(|index| format!("doc-{index:03} — Summary"))
                    .collect(),
                0,
                None,
            ),
            case(
                "201 top-level items caps at 199 plus footer",
                numbered_entries("doc-", 201, "Summary"),
                (0..199)
                    .map(|index| format!("doc-{index:03} — Summary"))
                    .chain(once("2 more entries · list the root folder".to_owned()))
                    .collect(),
                2,
                Some("2 more entries · list the root folder"),
            ),
        ]
    }

    fn multiline_map_cases() -> Vec<MapCase> {
        vec![
            case(
                "200 expanded items with multiline summaries render 200 lines",
                numbered_entries("f/item-", 199, "Line one\nLine two"),
                once("f/ · F · 199 entries".to_owned())
                    .chain((0..199).map(|index| format!("f/item-{index:03} — Line one Line two")))
                    .collect(),
                0,
                None,
            ),
            case(
                "200 top-level items with multiline summaries render 200 lines without footer",
                numbered_entries("doc-", 200, "Line one\r\nLine two"),
                (0..200)
                    .map(|index| format!("doc-{index:03} — Line one Line two"))
                    .collect(),
                0,
                None,
            ),
            case(
                "201 top-level items with multiline summaries cap at 199 plus footer on 200 lines",
                numbered_entries("doc-", 201, "Line one\r\nLine two\rLine three\n\nLine four"),
                (0..199)
                    .map(|index| format!("doc-{index:03} — Line one Line two Line three Line four"))
                    .chain(once("2 more entries · list the root folder".to_owned()))
                    .collect(),
                2,
                Some("2 more entries · list the root folder"),
            ),
        ]
    }

    #[test]
    fn build_knowledge_map_covers_folder_collapse_and_top_level_cap_cases() {
        for case in map_cases().into_iter().chain(multiline_map_cases()) {
            let map = build_knowledge_map(&case.entries, MAP_LINE_LIMIT);
            assert!(
                map.text.lines().count() <= MAP_LINE_LIMIT,
                "case: {}",
                case.name
            );
            let expected_text = case.expected_lines.join("\n");
            assert_eq!(map.text, expected_text, "case: {}", case.name);
            assert_eq!(map.more, case.expected_more, "case: {}", case.name);
            assert_eq!(
                map.more_line.as_deref(),
                case.expected_more_line,
                "case: {}",
                case.name
            );
            let expected_item_count =
                case.expected_lines.len() - usize::from(case.expected_more_line.is_some());
            assert_eq!(map.items.len(), expected_item_count, "case: {}", case.name);
        }

        let singular_footer = build_knowledge_map(&[entry("a", "1")], 0);
        assert_eq!(singular_footer.more, 1);
        assert_eq!(
            singular_footer.more_line.as_deref(),
            Some("1 more entry · list the root folder")
        );
        assert_eq!(singular_footer.text, "1 more entry · list the root folder");
    }
}
