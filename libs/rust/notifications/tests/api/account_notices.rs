use anyhow::Result;
use lorebay_core::Event;
use lorebay_notifications::{TypeRegistry, core_types};
use serde_json::{Value, json};
use uuid::Uuid;

use super::helpers::moment;

#[test]
fn sign_in_raises_notice_only_for_new_browser_after_first_sign_in() -> Result<()> {
    let registry = TypeRegistry::new(core_types())?;
    let kind = "account.signed_in";
    let notice = registry.types_for(kind, 1).unwrap();
    for metadata in [
        json!({"new_browser": true, "first_sign_in": true}),
        json!({"new_browser": false, "first_sign_in": false}),
        json!({"new_browser": "true", "first_sign_in": false}),
        json!({"first_sign_in": false}),
    ] {
        let event = account_event(kind, "CreateSession", metadata)?;
        assert!(
            notice.handler.fields(&event).is_none(),
            "Security notices call attention to a new browser only after the account's first sign-in"
        );
    }
    for metadata in [
        json!({"new_browser": true, "first_sign_in": false}),
        json!({"new_browser": true}),
    ] {
        let event = account_event(kind, "CreateSession", metadata)?;
        assert!(
            notice.handler.fields(&event).is_some(),
            "A new browser raises a notice when the event does not identify a first sign-in"
        );
    }
    Ok(())
}

fn account_event(kind: &str, operation: &str, metadata: Value) -> Result<Event> {
    let mut event = moment(kind, operation, serde_json::from_value(metadata)?)?;
    event.account_id = Some(Uuid::now_v7());
    Ok(event)
}
