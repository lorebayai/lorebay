use std::collections::BTreeSet;

use lorebay_core::{Hint, LiveMessage, Presence, Resync, Scope};
use serde::de::Error;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::outbox::{merge_hints, validate_hint};

pub(crate) const PAYLOAD_LIMIT: usize = 7_999;
pub(crate) const WAKE_PAYLOAD: &str = r#"{"wake":true}"#;

pub(crate) fn pack(hints: Vec<Hint>) -> String {
    let hints = merge_hints(hints);
    let scopes: Vec<_> = hints.iter().map(|hint| hint.scope).collect();
    if let Some(payload) = fitting_payload(&WireMessage::Hints {
        hints: hints.into_iter().map(WireHint::from).collect(),
        resync: None,
    }) {
        return payload;
    }

    let tenants: Option<BTreeSet<_>> = scopes.iter().map(scope_tenant).collect();
    if let Some(payload) = fitting_payload(&WireMessage::Resync {
        resync: WireResync::Scopes { scopes },
    }) {
        return payload;
    }

    // Only a global resync covers accounts after their precise scopes exceed the frame limit.
    if let Some(tenants) = tenants
        && let Some(payload) = fitting_payload(&WireMessage::Resync {
            resync: WireResync::Tenants {
                tenants: tenants.into_iter().collect(),
            },
        })
    {
        return payload;
    }
    r#"{"resync":"all"}"#.to_owned()
}

pub(crate) fn pack_presence(presence: Presence) -> Option<String> {
    fitting_payload(&WireMessage::Presence { presence })
}

pub(crate) fn unpack(payload: &str) -> Result<LiveMessage, serde_json::Error> {
    match serde_json::from_str::<WireMessage>(payload)? {
        WireMessage::Hints { hints, .. } => {
            let hints: Vec<Hint> = hints.into_iter().map(Hint::from).collect();
            for hint in &hints {
                validate_hint(hint).map_err(serde_json::Error::custom)?;
            }
            Ok(LiveMessage::Hints(hints))
        }
        WireMessage::Presence { presence } => Ok(LiveMessage::Presence(presence)),
        WireMessage::Resync { resync } => Ok(LiveMessage::Resync(resync.into())),
        WireMessage::Wake { wake: true } => Ok(LiveMessage::Wake),
        WireMessage::Wake { wake: false } => Err(serde_json::Error::custom("wake must be true")),
    }
}

fn fitting_payload(message: &WireMessage) -> Option<String> {
    serde_json::to_string(message)
        .ok()
        .filter(|payload| payload.len() <= PAYLOAD_LIMIT)
}

fn scope_tenant(scope: &Scope) -> Option<Uuid> {
    match *scope {
        Scope::Account { .. } | Scope::All => None,
        Scope::LiveView { tenant_id, .. }
        | Scope::Space { tenant_id, .. }
        | Scope::Tenant { tenant_id } => Some(tenant_id),
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct WireHint {
    #[serde(flatten)]
    scope: Scope,
    kinds: BTreeSet<String>,
}

impl From<Hint> for WireHint {
    fn from(hint: Hint) -> Self {
        Self::builder().scope(hint.scope).kinds(hint.kinds).build()
    }
}

impl From<WireHint> for Hint {
    fn from(hint: WireHint) -> Self {
        Self::builder().scope(hint.scope).kinds(hint.kinds).build()
    }
}

#[derive(Deserialize, Serialize)]
#[serde(untagged, deny_unknown_fields)]
enum WireMessage {
    Hints {
        hints: Vec<WireHint>,
        resync: Option<()>,
    },
    Presence {
        presence: Presence,
    },
    Resync {
        resync: WireResync,
    },
    Wake {
        wake: bool,
    },
}

#[derive(Deserialize, Serialize)]
#[serde(untagged, deny_unknown_fields)]
enum WireResync {
    All(WireResyncWord),
    Scopes { scopes: Vec<Scope> },
    Tenants { tenants: Vec<Uuid> },
}

impl From<WireResync> for Resync {
    fn from(resync: WireResync) -> Self {
        match resync {
            WireResync::All(WireResyncWord::All) => Self::All,
            WireResync::Scopes { scopes } => Self::Scopes(scopes),
            WireResync::Tenants { tenants } => Self::Tenants(tenants),
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum WireResyncWord {
    All,
}

#[cfg(test)]
mod tests {
    use lorebay_core::PresenceState;

    use super::*;

    const EMPTY_TENANT_PAYLOAD: &str = r#"{"hints":[{"scope":"tenant","tenant_id":"00000000-0000-0000-0000-000000000001","kinds":[""]}],"resync":null}"#;

    const SPACE_PAYLOAD: &str = r#"{"hints":[{"scope":"space","tenant_id":"00000000-0000-0000-0000-000000000001","space_id":"00000000-0000-0000-0000-000000000002","kinds":["task"]}],"resync":null}"#;

    type PayloadCase = (&'static str, Input, Option<LiveMessage>);

    enum Input {
        ExactHints(Vec<Hint>, String),
        Hints(Vec<Hint>),
        Payload(&'static str),
        Presence(Presence),
        Wake,
    }

    #[test]
    fn channel_payload_preserves_reach_within_byte_limit() {
        for (scenario, input, expected) in payload_cases() {
            let encoded = match input {
                Input::ExactHints(hints, wire) => {
                    let encoded = pack(hints);
                    assert_eq!(
                        encoded, wire,
                        "{scenario} uses the channel's flat UTF-8 envelope"
                    );
                    encoded
                }
                Input::Hints(hints) => pack(hints),
                Input::Payload(payload) => payload.to_owned(),
                Input::Presence(presence) => {
                    pack_presence(presence).expect("a presence fits in one channel message")
                }
                Input::Wake => WAKE_PAYLOAD.to_owned(),
            };
            assert!(
                encoded.len() <= 7_999,
                "{scenario} fits the channel's byte limit"
            );
            assert_eq!(
                unpack(&encoded).ok(),
                expected,
                "{scenario} reaches the expected scopes with its own message kind"
            );
        }
    }

    fn payload_cases() -> Vec<PayloadCase> {
        let tenant_id = Uuid::from_u128(1);
        let space = Scope::Space {
            tenant_id,
            space_id: Uuid::from_u128(2),
        };
        let single = hint(space, "task");
        let spaces = spaces_of_three_tenants();
        let tenants = (1_u128..=400)
            .map(|index| {
                hint(
                    Scope::Tenant {
                        tenant_id: Uuid::from_u128(index),
                    },
                    "task",
                )
            })
            .collect();
        let presence = Presence::builder()
            .stream_id(Uuid::from_u128(1))
            .person_id(Uuid::from_u128(2))
            .live_view(Uuid::from_u128(3))
            .state(PresenceState::Leaving)
            .build();
        let mut cases = vec![
            (
                "one flat space hint",
                Input::ExactHints(vec![single.clone()], SPACE_PAYLOAD.to_owned()),
                Some(LiveMessage::Hints(vec![single])),
            ),
            (
                "spaces of three tenants",
                Input::Hints(spaces.clone()),
                Some(LiveMessage::Resync(Resync::Tenants(vec![
                    Uuid::from_u128(1),
                    Uuid::from_u128(2),
                    Uuid::from_u128(3),
                ]))),
            ),
            (
                "four hundred tenants",
                Input::Hints(tenants),
                Some(LiveMessage::Resync(Resync::All)),
            ),
            (
                "presence",
                Input::Presence(presence.clone()),
                Some(LiveMessage::Presence(presence)),
            ),
            ("wake", Input::Wake, Some(LiveMessage::Wake)),
        ];
        cases.extend(fallback_cases(space, spaces));
        cases.extend(boundary_cases(tenant_id));
        cases
    }

    fn spaces_of_three_tenants() -> Vec<Hint> {
        (0_u128..400)
            .map(|index| {
                hint(
                    Scope::Space {
                        tenant_id: Uuid::from_u128(index % 3 + 1),
                        space_id: Uuid::from_u128(index + 10),
                    },
                    "task",
                )
            })
            .collect()
    }

    fn fallback_cases(space: Scope, mut spaces: Vec<Hint>) -> Vec<PayloadCase> {
        let account = Scope::Account {
            account_id: Uuid::from_u128(4),
        };
        let huge = "task".repeat(2_000);
        spaces.push(hint(account, "person"));
        let duplicates = vec![hint(space, &"task".repeat(1_000)); 3];
        let merged = Hint::builder()
            .scope(space)
            .kinds(["file".to_owned(), "task".repeat(1_000)])
            .build();
        [
            (
                "overflowing kinds",
                Input::Hints(vec![hint(space, &huge), hint(account, "person")]),
                Some(LiveMessage::Resync(Resync::Scopes(vec![account, space]))),
            ),
            (
                "overflowing precise scopes containing an account",
                Input::Hints(spaces),
                Some(LiveMessage::Resync(Resync::All)),
            ),
            (
                "duplicate hints",
                Input::Hints(
                    duplicates
                        .into_iter()
                        .chain([hint(space, "file")])
                        .collect(),
                ),
                Some(LiveMessage::Hints(vec![merged])),
            ),
            (
                "ordinary global hint",
                Input::Payload(r#"{"hints":[{"scope":"all","kinds":["task"]}],"resync":null}"#),
                None,
            ),
            (
                "ambiguous envelope",
                Input::Payload(r#"{"wake":true,"resync":"all"}"#),
                None,
            ),
        ]
        .into()
    }

    fn boundary_cases(tenant_id: Uuid) -> Vec<PayloadCase> {
        let scope = Scope::Tenant { tenant_id };
        let escaped_multibyte = "\"é";
        let padding = "a".repeat(7_999 - EMPTY_TENANT_PAYLOAD.len() - 4);
        let exact = hint(scope, &format!("{escaped_multibyte}{padding}"));
        let wire = EMPTY_TENANT_PAYLOAD.replace(r#"[""]"#, &format!(r#"["\"é{padding}"]"#));
        let over = hint(scope, &format!("{escaped_multibyte}{padding}a"));
        vec![
            (
                "exact limit with an escape and multibyte character",
                Input::ExactHints(vec![exact.clone()], wire),
                Some(LiveMessage::Hints(vec![exact])),
            ),
            (
                "one byte beyond the limit",
                Input::Hints(vec![over]),
                Some(LiveMessage::Resync(Resync::Scopes(vec![scope]))),
            ),
        ]
    }

    fn hint(scope: Scope, kind: &str) -> Hint {
        Hint::builder()
            .scope(scope)
            .kinds([kind.to_owned()])
            .build()
    }
}
