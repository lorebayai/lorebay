use lorebay_core::{PersonWordPlace, ServerWordPlace, ServerWords};
use lorebay_messages::{Value, message};

use super::kinds::messages;

pub fn words() -> ServerWords {
    ServerWords::default()
        .entry_message(PersonWordPlace::AccountJoinPrompt, |input| {
            Some(message!(
                messages,
                "ref-account-join",
                namespace = Value::Text(input.namespace.clone()),
                address = Value::Text(input.mcp_address.clone()),
            ))
        })
        .entry(ServerWordPlace::RequestWaiting, |input| {
            Some(format!(
                "{} waits on {}; open {} (request {}).",
                input.key, input.person, input.destination, input.request_id
            ))
        })
        .entry(ServerWordPlace::FirstSpaceNextStep, |input| {
            Some(if input.sponsor_can_create_spaces {
                format!(
                    "Ask {} what to make a space for, or for a space's join prompt.",
                    input.sponsor
                )
            } else {
                format!("Ask {} for a space's join prompt.", input.sponsor)
            })
        })
        .entry(ServerWordPlace::AgentNoSpace, |input| {
            Some(format!(
                "{} needs a space. Ask {} for its join prompt.",
                input.agent, input.sponsor
            ))
        })
        .entry(ServerWordPlace::InboxTail, |input| {
            input.inbox_released.then(|| {
                format!(
                    "Open {}/inbox?namespace={} to read them.",
                    input.host, input.namespace_id
                )
            })
        })
        .entry_message(PersonWordPlace::JoinPromptConnectLine, |input| {
            Some(message!(
                messages,
                "ref-connect-line",
                tool = Value::Text(input.tool.clone()),
                host = Value::Text(input.host.clone()),
            ))
        })
        .entry_message(PersonWordPlace::SponsorOnlyAgentControl, |_| {
            Some(message!(messages, "ref-sponsor-control"))
        })
        .entry(ServerWordPlace::DepartedSponsorBringBack, |input| {
            Some(format!(
                "An organization administrator can invite {} back to {}.",
                input.sponsor, input.tenant
            ))
        })
}
