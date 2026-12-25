use std::collections::BTreeMap;
use std::ops::RangeInclusive;

use thiserror::Error;
use tracing::error;

use super::EmailRule::{Always, ByCategory, Never};
use super::NotificationClass::{Activity, Security, Transactional};
use super::{
    Category, EmailPace, EventPolicy, Fields, HostKind, NotificationType, RenderContext,
    RenderedText, UpdateKind,
};

/// A checked catalog of notification types and the event schemas they read.
#[derive(Debug)]
pub struct TypeRegistry {
    types: Vec<NotificationType>,
    by_key: BTreeMap<String, usize>,
    by_kind: BTreeMap<String, Moments>,
    host_handler_version: i32,
}

/// An invalid or conflicting declaration in a notification catalog.
#[derive(Clone, Debug, Eq, Error, PartialEq)]
pub enum TypeRegistryError {
    #[error("addressed type {key} must omit its Inbox kind")]
    AddressedInbox { key: String },
    #[error("type {key} pairs its class and email rule in a way no type may")]
    ClassAndEmail { key: String },
    #[error("type {key} has batched policies with conflicting Activity categories")]
    ConflictingBatchedCategory { key: String },
    #[error("Host kind {key} has conflicting labels or groups")]
    ConflictingHostKind { key: String },
    #[error("type {key} is declared more than once")]
    DuplicateKey { key: String },
    #[error("type {key} declares host handler version {version}, but versions start at 0")]
    InvalidHostHandlerVersion { key: String, version: i32 },
    #[error("type {key} claims {kind} schema version {version}, but versions start at 1")]
    InvalidSchemaVersion {
        key: String,
        kind: String,
        version: i16,
    },
    #[error("Host kind {key} needs a valid prefixed key and a non-blank label")]
    MalformedHostKind { key: String },
    #[error("type {key} has a malformed key")]
    MalformedKey { key: String },
    #[error("types {first} and {second} both claim {kind} schema version {version}")]
    OverlappingMoment {
        kind: String,
        version: i16,
        first: String,
        second: String,
    },
    #[error("type {key} uses a key reserved for the crate's own emails")]
    ReservedKey { key: String },
}

impl TypeRegistry {
    /// Checks the declarations and preserves their order for presentation.
    ///
    /// Type and Host kind keys contain 3 to 128 ASCII characters in two or more dot-separated
    /// segments. Each segment starts with a lowercase letter and continues with lowercase
    /// letters, digits or underscores. The `notifications.` prefix is reserved for email keys.
    ///
    /// # Errors
    ///
    /// Rejects invalid keys and class/email pairs, duplicate type keys, addressed types with
    /// an Inbox kind, conflicting batched Activity categories, negative host handler versions,
    /// schema versions below one or claimed by multiple types, blank Host kind labels, and
    /// conflicting labels or groups for the same Host kind.
    pub fn new(mut types: Vec<NotificationType>) -> Result<Self, TypeRegistryError> {
        let mut by_key = BTreeMap::new();
        let mut by_kind = BTreeMap::new();
        let mut host_kinds = BTreeMap::new();
        let mut host_handler_version = 0;

        for notice in &mut types {
            for versions in notice.moments.values_mut() {
                normalize_versions(versions);
            }
        }

        for (index, notice) in types.iter().enumerate() {
            validate_type(notice, &mut host_kinds)?;
            if by_key.insert(notice.key.clone(), index).is_some() {
                return Err(TypeRegistryError::DuplicateKey {
                    key: notice.key.clone(),
                });
            }
            host_handler_version = host_handler_version.max(notice.host_handler_version);
            index_moments(&mut by_kind, &types, index)?;
        }
        for moments in by_kind.values_mut() {
            moments.versions = moments.types.keys().copied().collect();
        }

        Ok(Self {
            types,
            by_key,
            by_kind,
            host_handler_version,
        })
    }

    /// Returns the highest `host_handler_version` declared among the registered types, or `0`.
    pub const fn host_handler_version(&self) -> i32 {
        self.host_handler_version
    }

    /// Iterates the checked types in declaration order.
    pub fn types(&self) -> impl Iterator<Item = &NotificationType> {
        self.types.iter()
    }

    /// Finds the registered type for this key, if any.
    pub fn get(&self, key: &str) -> Option<&NotificationType> {
        let index = *self.by_key.get(key)?;
        self.types.get(index)
    }

    /// Finds the one registered type that reads the event's kind and schema version, if any.
    pub fn types_for(&self, kind: &str, version: i16) -> Option<&NotificationType> {
        let index = *self.by_kind.get(kind)?.types.get(&version)?;
        self.types.get(index)
    }

    /// The registered event kinds and their sorted, distinct schema versions.
    pub fn kinds(&self) -> BTreeMap<String, Vec<i16>> {
        self.by_kind
            .iter()
            .map(|(kind, moments)| (kind.clone(), moments.versions.clone()))
            .collect()
    }

    /// The registered schemas plus any extra schemas a consumer reads without a type.
    pub fn kinds_with(&self, extra: &[(&str, i16)]) -> BTreeMap<String, Vec<i16>> {
        let mut kinds = self.kinds();
        for &(kind, version) in extra {
            kinds.entry(kind.to_owned()).or_default().push(version);
        }
        for versions in kinds.values_mut() {
            normalize_versions(versions);
        }
        kinds
    }

    /// Borrows the sorted, distinct schema versions, or `None` when no version is registered.
    pub fn versions(&self, kind: &str) -> Option<&[i16]> {
        self.by_kind
            .get(kind)
            .map(|moments| moments.versions.as_slice())
    }

    /// Renders the stored fields. Logs an error and returns `None` for an unknown key or unreadable fields.
    pub fn render(
        &self,
        key: &str,
        fields: &Fields,
        context: &RenderContext,
    ) -> Option<RenderedText> {
        let Some(notice) = self.get(key) else {
            error!("notification update has an unregistered type");
            return None;
        };
        let text = notice.handler.render(fields, context);
        if text.is_none() {
            error!(type_key = key, "notification fields cannot be rendered");
        }
        text
    }

    pub(crate) fn email_text(
        &self,
        key: &str,
        fields: &Fields,
        context: &RenderContext,
    ) -> Option<RenderedText> {
        let Some(notice) = self.get(key) else {
            error!("notification update has an unregistered type");
            return None;
        };
        let text = notice.handler.email_text(fields, context);
        if text.is_none() {
            error!(type_key = key, "notification fields cannot be rendered");
        }
        text
    }
}

#[derive(Debug, Default)]
struct Moments {
    types: BTreeMap<i16, usize>,
    versions: Vec<i16>,
}

fn validate_type<'a>(
    notice: &'a NotificationType,
    host_kinds: &mut BTreeMap<&'a str, &'a HostKind>,
) -> Result<(), TypeRegistryError> {
    if !valid_prefixed_key(&notice.key) {
        return Err(TypeRegistryError::MalformedKey {
            key: notice.key.clone(),
        });
    }
    if notice.key.starts_with("notifications.") {
        return Err(TypeRegistryError::ReservedKey {
            key: notice.key.clone(),
        });
    }
    if notice.host_handler_version < 0 {
        return Err(TypeRegistryError::InvalidHostHandlerVersion {
            key: notice.key.clone(),
            version: notice.host_handler_version,
        });
    }

    let addressed = notice.address.is_some();
    let mut batched_category = None;
    for policy in notice.all_policies() {
        check_class_and_email(&notice.key, addressed, &policy)?;
        if addressed && policy.update_kind.is_some() {
            return Err(TypeRegistryError::AddressedInbox {
                key: notice.key.clone(),
            });
        }
        if policy.email.pace() == Some(EmailPace::Batched)
            && let Activity {
                category: Some(category),
            } = policy.class
            && *batched_category.get_or_insert(category) != category
        {
            return Err(TypeRegistryError::ConflictingBatchedCategory {
                key: notice.key.clone(),
            });
        }
    }

    for update_kind in notice.update_kind.iter().chain(
        notice
            .extra_policies
            .iter()
            .filter_map(|p| p.update_kind.as_ref()),
    ) {
        if let UpdateKind::Host(kind) = update_kind {
            check_host_kind(kind, host_kinds)?;
        }
    }
    Ok(())
}

fn check_host_kind<'a>(
    kind: &'a HostKind,
    host_kinds: &mut BTreeMap<&'a str, &'a HostKind>,
) -> Result<(), TypeRegistryError> {
    if !valid_prefixed_key(&kind.key) || kind.label.trim().is_empty() {
        return Err(TypeRegistryError::MalformedHostKind {
            key: kind.key.clone(),
        });
    }
    if host_kinds
        .insert(&kind.key, kind)
        .is_some_and(|previous| previous != kind)
    {
        return Err(TypeRegistryError::ConflictingHostKind {
            key: kind.key.clone(),
        });
    }
    Ok(())
}

fn check_class_and_email(
    key: &str,
    addressed: bool,
    policy: &EventPolicy,
) -> Result<(), TypeRegistryError> {
    let reminds = policy.email.pace() == Some(EmailPace::Reminder);
    if reminds
        && !matches!(
            (policy.class, &policy.email),
            (
                Activity {
                    category: Some(Category::WaitingOnYou)
                },
                ByCategory { .. }
            )
        )
    {
        return Err(TypeRegistryError::ClassAndEmail {
            key: key.to_owned(),
        });
    }
    if !matches!(
        (policy.class, &policy.email, addressed),
        (Activity { category: None }, Always { .. }, true)
            | (Activity { category: None }, Never, false)
            | (Activity { category: Some(_) }, ByCategory { .. }, false)
            | (Security, Always { .. }, false)
            | (Transactional, Always { .. } | Never, false)
    ) {
        return Err(TypeRegistryError::ClassAndEmail {
            key: key.to_owned(),
        });
    }
    Ok(())
}

fn valid_prefixed_key(key: &str) -> bool {
    const KEY_LENGTH: RangeInclusive<usize> = 3..=128;

    let bytes = key.as_bytes();
    if !KEY_LENGTH.contains(&bytes.len()) {
        return false;
    }
    let mut start = true;
    let mut dots = 0;
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        if start {
            if !byte.is_ascii_lowercase() {
                return false;
            }
            start = false;
        } else if byte == b'.' {
            dots += 1;
            start = true;
        } else if !byte.is_ascii_lowercase() && !byte.is_ascii_digit() && byte != b'_' {
            return false;
        }
        index += 1;
    }
    !start && dots >= 1
}

fn index_moments(
    by_kind: &mut BTreeMap<String, Moments>,
    types: &[NotificationType],
    index: usize,
) -> Result<(), TypeRegistryError> {
    let notice = &types[index];
    for (kind, versions) in &notice.moments {
        if versions.is_empty() {
            continue;
        }
        let moments = by_kind.entry(kind.clone()).or_default();
        for &version in versions {
            if version < 1 {
                return Err(TypeRegistryError::InvalidSchemaVersion {
                    key: notice.key.clone(),
                    kind: kind.clone(),
                    version,
                });
            }
            if let Some(first) = moments.types.insert(version, index) {
                return Err(TypeRegistryError::OverlappingMoment {
                    kind: kind.clone(),
                    version,
                    first: types[first].key.clone(),
                    second: notice.key.clone(),
                });
            }
        }
    }
    Ok(())
}

fn normalize_versions(versions: &mut Vec<i16>) {
    versions.sort_unstable();
    versions.dedup();
}
