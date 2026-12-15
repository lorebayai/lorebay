use lorebay_core::{ServerWordPlace, ServerWords};

pub fn words() -> ServerWords {
    ServerWords::default()
        .entry(ServerWordPlace::RequestWaiting, |input| Some(format!("{} waits on {}; open {} (request {}).", input.key, input.person, input.destination, input.request_id)))
        .entry(ServerWordPlace::FirstSpaceNextStep, |input| {
            let create = if input.sponsor_can_create_spaces && !input.agent.is_empty() { " or create a space for them" } else { "" };
            Some(format!("Ask {} for a space's join prompt{create}.", input.sponsor))
        })
        .entry(ServerWordPlace::AgentNoSpace, |input| Some(format!("{} needs a space. Ask {} for its join prompt.", input.agent, input.sponsor)))
        .entry(ServerWordPlace::InboxTail, |input| {
            Some(if input.inbox_released {
                format!("Open {}/inbox?namespace={} to read them.", input.host, input.namespace)
            } else {
                "Read them with lorebay request list.".into()
            })
        })
        .entry(ServerWordPlace::JoinPromptConnectLine, |input| Some(format!("{} connects from its vendor's network. {} must be reachable over public HTTPS, or use a coding tool on your network.", input.tool, input.host)))
        .entry(ServerWordPlace::SponsorOnlyAgentControl, |input| {
            let space = input.space.as_ref().map(|space|format!(" from {space}")).unwrap_or_default();
            Some(format!("Ask {} or your organization administrator to {} {}{space}.", input.sponsor, input.action, input.agent))
        })
        .entry(ServerWordPlace::DepartedSponsorBringBack, |input| Some(format!("an organization administrator can invite {} back to {}.", input.sponsor, input.tenant)))
}
