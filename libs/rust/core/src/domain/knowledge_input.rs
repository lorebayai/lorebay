use icu_casemap::CaseMapper;
use lorebay_messages::{Message, Value, message};
use lorebay_types::{INDEXED_LINE_CEILING, Reference, is_id_shaped};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

use super::key::{ItemRef, KeyKind, is_key_shaped};
use crate::{check_changed, messages};
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum KnowledgeInputError {
    #[error("{}", self.message().english())]
    DisplayName,
    #[error("{}", self.message().english())]
    Empty(&'static str),
    #[error("{}", self.message().english())]
    InvalidFiles,
    #[error("{}", self.message().english())]
    InvalidTarget,
    #[error("{}", self.message().english())]
    KeyShapedName,
    #[error("{}", self.message().english())]
    MultipleLines(&'static str),
    #[error("{}", self.message().english())]
    Name,
    #[error("{}", self.message().english())]
    NoChanges,
    #[error("{}", self.message().english())]
    NotAccepted(&'static str),
    #[error("{}", self.message().english())]
    NulByte(&'static str),
    #[error("{}", self.message().english())]
    PathChange,
    #[error("{}", self.message().english())]
    ReservedName,
    #[error("{}", self.message().english())]
    RollbackVersion,
    #[error("{}", self.message().english())]
    TooManyCharacters {
        field: &'static str,
        actual: usize,
        limit: usize,
    },
    #[error("{}", self.message().english())]
    TooManyFiles,
    #[error("{}", self.message().english())]
    Version,
}

impl KnowledgeInputError {
    /// The field refusal's words.
    pub fn message(&self) -> Message {
        let number = |value: usize| Value::Number(i64::try_from(value).unwrap_or(i64::MAX));
        match self {
            Self::DisplayName => {
                message!(messages, "core-validation-failed-knowledge-display-name")
            }
            Self::Empty(_) => message!(messages, "core-validation-failed-empty"),
            Self::InvalidTarget => message!(messages, "core-validation-failed-knowledge-target"),
            Self::InvalidFiles => message!(messages, "core-validation-failed-knowledge-files"),
            Self::KeyShapedName => {
                message!(messages, "core-validation-failed-knowledge-key-shaped-name")
            }
            Self::MultipleLines(_) => {
                message!(messages, "core-validation-failed-knowledge-multiple-lines")
            }
            Self::Name => message!(messages, "core-validation-failed-knowledge-path"),
            Self::NoChanges => message!(messages, "core-validation-failed-knowledge-no-changes"),
            Self::NotAccepted(_) => {
                message!(messages, "core-validation-failed-knowledge-not-accepted")
            }
            Self::NulByte(_) => message!(messages, "core-validation-failed-nul-byte"),
            Self::PathChange => message!(messages, "core-validation-failed-knowledge-path-change"),
            Self::ReservedName => {
                message!(messages, "core-validation-failed-knowledge-reserved-name")
            }
            Self::RollbackVersion => {
                message!(
                    messages,
                    "core-validation-failed-knowledge-rollback-version"
                )
            }
            Self::TooManyCharacters {
                field,
                actual,
                limit,
            } => message!(
                messages,
                "core-validation-failed-knowledge-too-many-chars",
                field = Value::Text((*field).to_owned()),
                actual = number(*actual),
                limit = number(*limit),
            ),
            Self::TooManyFiles => message!(messages, "core-validation-failed-knowledge-file-count"),
            Self::Version => message!(messages, "core-validation-failed-knowledge-version"),
        }
    }

    pub const fn field(&self) -> &'static str {
        match self {
            Self::DisplayName => "name",
            Self::Empty(field)
            | Self::MultipleLines(field)
            | Self::NotAccepted(field)
            | Self::NulByte(field)
            | Self::TooManyCharacters { field, .. } => field,
            Self::InvalidTarget => "target",
            Self::InvalidFiles | Self::TooManyFiles => "files",
            Self::KeyShapedName | Self::Name | Self::PathChange | Self::ReservedName => "path",
            Self::NoChanges => "body",
            Self::RollbackVersion | Self::Version => "version",
        }
    }
}

#[derive(Clone, Debug)]
pub struct KnowledgeTarget {
    pub(crate) path: Option<String>,
    pub(crate) key: Option<String>,
}

impl KnowledgeTarget {
    pub fn from_reference(reference: String) -> Result<Self, KnowledgeInputError> {
        if matches!(Reference::parse(&reference), Reference::Id(_)) {
            Ok(Self {
                path: None,
                key: Some(reference),
            })
        } else if is_key_shaped(KeyKind::Knowledge, &reference) {
            Self::new(None, Some(reference))
        } else {
            Self::new(Some(reference), None)
        }
    }

    pub fn new(path: Option<String>, key: Option<String>) -> Result<Self, KnowledgeInputError> {
        if path.is_some() == key.is_some() {
            return Err(KnowledgeInputError::InvalidTarget);
        }
        if let Some(path) = &path {
            validate_knowledge_path(path)?;
        }
        Ok(Self { path, key })
    }

    pub(crate) fn item(&self) -> Option<ItemRef<'_>> {
        self.key
            .as_deref()
            .map(|key| ItemRef::parse(KeyKind::Knowledge, key))
    }
}

#[derive(Clone, Debug)]
pub struct VersionedKnowledgeTarget {
    pub(crate) target: KnowledgeTarget,
    pub(crate) version: i64,
}

impl VersionedKnowledgeTarget {
    pub fn new(target: KnowledgeTarget, version: i64) -> Result<Self, KnowledgeInputError> {
        if version < 1 {
            return Err(KnowledgeInputError::Version);
        }
        Ok(Self { target, version })
    }
}

#[derive(Clone, Debug)]
pub struct NewKnowledgeEntry {
    pub(crate) path: String,
    pub(crate) display_name: Option<String>,
    pub(crate) summary: String,
    pub(crate) content: String,
}

impl NewKnowledgeEntry {
    pub fn new(
        path: String,
        display_name: Option<String>,
        summary: String,
        content: String,
    ) -> Result<Self, KnowledgeInputError> {
        validate_new_knowledge_path(&path)?;
        if let Some(name) = &display_name {
            validate_display_name(name)?;
        }
        validate_summary(&summary)?;
        validate_content(&content)?;
        Ok(Self {
            path,
            display_name,
            summary,
            content,
        })
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct KnowledgeChanges {
    pub(crate) path: Option<String>,
    pub(crate) display_name: DisplayNameChange,
    pub(crate) summary: Option<String>,
    pub(crate) content: Option<String>,
    pub(crate) rule: Option<bool>,
    pub(crate) files: KnowledgeFileChanges,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub(crate) struct KnowledgeFileChanges {
    pub keep: Option<Vec<Uuid>>,
    pub attach: Vec<Uuid>,
    pub remove: Vec<Uuid>,
}

impl KnowledgeFileChanges {
    pub(crate) fn changes_files(&self) -> bool {
        !self.attach.is_empty() || !self.remove.is_empty()
    }
}

impl KnowledgeChanges {
    pub fn new(
        path: Option<String>,
        display_name: DisplayNameChange,
        summary: Option<String>,
        content: Option<String>,
        rule: Option<bool>,
    ) -> Result<Self, KnowledgeInputError> {
        Self::with_files(
            (path, display_name),
            (summary, content),
            rule,
            KnowledgeFileChanges::default(),
        )
    }

    /// Supplies the IDs to keep when editing the entry. An empty list removes every attachment.
    pub fn edit_with_files(
        display_name: DisplayNameChange,
        summary: Option<String>,
        content: Option<String>,
        keep: Option<Vec<Uuid>>,
    ) -> Result<Self, KnowledgeInputError> {
        Self::with_files(
            (None, display_name),
            (summary, content),
            None,
            KnowledgeFileChanges {
                keep,
                ..Default::default()
            },
        )
    }

    pub(super) fn with_files(
        (path, display_name): (Option<String>, DisplayNameChange),
        (summary, content): (Option<String>, Option<String>),
        rule: Option<bool>,
        files: KnowledgeFileChanges,
    ) -> Result<Self, KnowledgeInputError> {
        if path.is_none()
            && display_name == DisplayNameChange::Keep
            && summary.is_none()
            && content.is_none()
            && rule.is_none()
            && files.keep.is_none()
            && !files.changes_files()
        {
            return Err(KnowledgeInputError::NoChanges);
        }
        if let Some(path) = &path {
            validate_new_knowledge_path(path)?;
        }
        if let DisplayNameChange::Set(name) = &display_name {
            validate_display_name(name)?;
        }
        if let Some(summary) = &summary {
            validate_summary(summary)?;
        }
        if let Some(content) = &content {
            validate_content(content)?;
        }
        Ok(Self {
            path,
            display_name,
            summary,
            content,
            rule,
            files,
        })
    }
}

/// Text fields a decider may change before approving a proposal; the Rule mark is never editable.
#[derive(Clone, Debug)]
pub struct ApprovalEdit {
    pub(crate) path: Option<String>,
    pub(crate) display_name: DisplayNameChange,
    pub(crate) summary: Option<String>,
    pub(crate) content: Option<String>,
}

impl ApprovalEdit {
    pub fn new(
        path: Option<String>,
        display_name: DisplayNameChange,
        summary: Option<String>,
        content: Option<String>,
    ) -> Result<Self, KnowledgeInputError> {
        let validated = KnowledgeChanges::new(path, display_name, summary, content, None)?;
        Ok(Self {
            path: validated.path,
            display_name: validated.display_name,
            summary: validated.summary,
            content: validated.content,
        })
    }

    pub(crate) fn has_content(&self) -> bool {
        self.content.is_some()
    }

    pub(crate) fn into_changes(self) -> KnowledgeChanges {
        KnowledgeChanges {
            path: self.path,
            display_name: self.display_name,
            summary: self.summary,
            content: self.content,
            rule: None,
            files: KnowledgeFileChanges::default(),
        }
    }
}

pub(super) fn validate_knowledge_path(path: &str) -> Result<(), KnowledgeInputError> {
    if path.is_empty() {
        return Err(KnowledgeInputError::Empty("path"));
    }
    if path.split('/').any(|level| {
        level.is_empty()
            || matches!(level, "." | "..")
            || level.trim() != level
            || level.chars().any(char::is_control)
    }) {
        return Err(KnowledgeInputError::Name);
    }
    if let Some(level) = path.split('/').next() {
        if matches!(
            level.to_ascii_lowercase().as_str(),
            "health" | "proposals" | "propose" | "rules"
        ) {
            return Err(KnowledgeInputError::ReservedName);
        }
        if is_key_shaped(KeyKind::Knowledge, level) {
            return Err(KnowledgeInputError::KeyShapedName);
        }
    }
    Ok(())
}

/// Only for a path being set: a stored one may have an ID's shape and is still read and reused.
pub(super) fn validate_new_knowledge_path(path: &str) -> Result<(), KnowledgeInputError> {
    validate_knowledge_path(path)?;
    if path.split('/').next().is_some_and(is_id_shaped) {
        return Err(KnowledgeInputError::KeyShapedName);
    }
    Ok(())
}

pub(crate) fn validate_rationale(value: &str) -> Result<String, KnowledgeInputError> {
    reject_nul_byte("rationale", value)?;
    if value.trim().is_empty() {
        return Err(KnowledgeInputError::Empty("rationale"));
    }
    if value.contains(['\r', '\n']) {
        return Err(KnowledgeInputError::MultipleLines("rationale"));
    }
    Ok(value.to_owned())
}

pub(super) fn check_knowledge_length(
    field: &'static str,
    value: &str,
    stored: Option<&str>,
    limit: usize,
) -> Result<(), KnowledgeInputError> {
    check_changed(value, stored, limit).map_err(|over| KnowledgeInputError::TooManyCharacters {
        field,
        actual: over.actual,
        limit: over.limit,
    })
}

fn reject_nul_byte(field: &'static str, value: &str) -> Result<(), KnowledgeInputError> {
    super::reject_nul(value, || KnowledgeInputError::NulByte(field))
}

fn validate_summary(summary: &str) -> Result<(), KnowledgeInputError> {
    if summary.is_empty() {
        return Err(KnowledgeInputError::Empty("summary"));
    }
    reject_nul_byte("summary", summary)
}

fn validate_content(content: &str) -> Result<(), KnowledgeInputError> {
    if content.is_empty() {
        return Err(KnowledgeInputError::Empty("content"));
    }
    reject_nul_byte("content", content)
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
pub enum DisplayNameChange {
    Clear,
    #[default]
    Keep,
    Set(String),
}

impl From<Option<Option<String>>> for DisplayNameChange {
    fn from(value: Option<Option<String>>) -> Self {
        match value {
            None => Self::Keep,
            Some(None) => Self::Clear,
            Some(Some(name)) => Self::Set(name),
        }
    }
}

fn validate_display_name(name: &str) -> Result<(), KnowledgeInputError> {
    if name.is_empty() {
        return Err(KnowledgeInputError::Empty("name"));
    }
    if name.trim() != name || name.chars().any(char::is_control) {
        return Err(KnowledgeInputError::DisplayName);
    }
    Ok(())
}

pub(super) fn derive_knowledge_display_name(path: &str) -> String {
    let last = path
        .rsplit('/')
        .next()
        .unwrap_or(path)
        .replace(['-', '_'], " ");
    let mut chars = last.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().collect::<String>() + chars.as_str())
        .unwrap_or_default()
}

pub(super) fn derive_knowledge_title(path: &str, content: Option<&str>) -> String {
    let fallback = derive_knowledge_display_name(path);
    let Some(heading) = content.and_then(first_line_heading) else {
        return fallback;
    };
    let caseless = CaseMapper::new();
    if heading.chars().count() <= INDEXED_LINE_CEILING as usize
        && caseless.fold_string(heading) == caseless.fold_string(&fallback)
    {
        heading.to_owned()
    } else {
        fallback
    }
}

// Kept separate from display_name so derived casing never poses as an author's name.
pub(super) fn stored_derived_display_name(
    path: &str,
    display_name: Option<&str>,
    content: Option<&str>,
) -> Option<String> {
    if display_name.is_some() {
        return None;
    }
    let fallback = derive_knowledge_display_name(path);
    let title = derive_knowledge_title(path, content);
    (title != fallback).then_some(title)
}

fn first_line_heading(content: &str) -> Option<&str> {
    let line = content.split(['\r', '\n']).next()?;
    let trimmed = line
        .strip_prefix("   ")
        .or_else(|| line.strip_prefix("  "))
        .or_else(|| line.strip_prefix(' '))
        .unwrap_or(line);
    let hashes = trimmed.bytes().take_while(|byte| *byte == b'#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let rest = trimmed[hashes..]
        .strip_prefix([' ', '\t'])?
        .trim_matches([' ', '\t']);
    let without_close = rest.trim_end_matches('#');
    let text = if without_close.len() != rest.len()
        && (without_close.is_empty() || without_close.ends_with([' ', '\t']))
    {
        without_close.trim_end_matches([' ', '\t'])
    } else {
        rest
    };
    (!text.is_empty()).then_some(text)
}
