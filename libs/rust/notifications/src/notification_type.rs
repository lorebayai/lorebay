use std::collections::BTreeMap;
use std::sync::Arc;

use lorebay_core::Event;
use typed_builder::TypedBuilder;

/// Returns the IDs of the accounts an event notifies.
pub type Recipients = Arc<dyn Fn(&Event) -> Vec<String> + Send + Sync>;

/// A kind of notification: the events that raise it, who receives it and its text.
#[derive(Clone, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NotificationType {
    /// Names the type for good; a host's names carry the host's prefix.
    pub name: String,
    /// The event kinds that raise it.
    pub from_events: Vec<String>,
    #[builder(setter(!into))]
    pub recipients: Recipients,
    /// Each template's source, keyed by where it renders, such as `inbox` or `email`.
    pub templates: BTreeMap<String, String>,
}
