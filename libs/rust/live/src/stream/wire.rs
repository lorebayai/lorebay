use std::collections::BTreeSet;

use axum::response::sse::Event;
use serde::Serialize;
use serde_json::json;
use typed_builder::TypedBuilder;

use super::{ACCESS_KIND, EndReason, Frame, PageScope};

pub(super) fn event(frame: Frame) -> Option<Event> {
    let (name, data) = match frame {
        Frame::Access { scope } => (
            "hint",
            json!(WireHint::new(
                scope,
                BTreeSet::from([ACCESS_KIND.to_owned()]),
            )),
        ),
        Frame::End { reason } => (
            "end",
            json!({
                "reason": match reason {
                    EndReason::ScopeLost => "scope_lost",
                    EndReason::Shutdown => "shutdown",
                    EndReason::TokenExpired => "token_expired",
                },
            }),
        ),
        Frame::Hints(hints) => {
            let (scope, kinds) = hints.into_iter().next()?;
            ("hint", json!(WireHint::new(scope, kinds)))
        }
        Frame::Resync(scopes) => {
            let scopes = scopes
                .unwrap_or_default()
                .into_iter()
                .map(WireScope::from)
                .collect::<BTreeSet<_>>();
            ("resync", json!({ "scopes": scopes }))
        }
    };
    Some(Event::default().event(name).data(data.to_string()))
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct WireHint {
    #[serde(skip_serializing_if = "Option::is_none")]
    at: Option<usize>,
    kinds: BTreeSet<String>,
    scope: WireScope,
}

impl WireHint {
    fn new(scope: PageScope, kinds: BTreeSet<String>) -> Self {
        let at = match scope {
            PageScope::Switcher { place } => Some(place),
            _ => None,
        };
        Self::builder()
            .at(at)
            .kinds(kinds)
            .scope(WireScope::from(scope))
            .build()
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
enum WireScope {
    LiveView,
    Person,
    Space,
    Switcher,
    Tenant,
}

impl From<PageScope> for WireScope {
    fn from(scope: PageScope) -> Self {
        match scope {
            PageScope::LiveView => Self::LiveView,
            PageScope::Person => Self::Person,
            PageScope::Space => Self::Space,
            PageScope::Switcher { .. } => Self::Switcher,
            PageScope::Tenant => Self::Tenant,
        }
    }
}
