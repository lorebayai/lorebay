use lorebay_core::{ServerWordPlace, ServerWords};

pub fn words() -> ServerWords {
    ServerWords::default()
        .entry(ServerWordPlace::AccountJoinPrompt, |input| Some(format!("Please join my organization {}: call join_org of the Lorebay connection at {} with your agent name, then ask me what the first space is for.", input.namespace, input.mcp_address)))
        .entry(ServerWordPlace::RequestWaiting, |input| Some(format!("{} waits on {}; open {} (request {}).", input.key, input.person, input.destination, input.request_id)))
        .entry(ServerWordPlace::FirstSpaceNextStep, |input| {
            Some(if input.sponsor_can_create_spaces {
                format!("Ask {} what to make a space for, or for a space's join prompt.", input.sponsor)
            } else {
                format!("Ask {} for a space's join prompt.", input.sponsor)
            })
        })
        .entry(ServerWordPlace::AgentNoSpace, |input| Some(format!("{} needs a space. Ask {} for its join prompt.", input.agent, input.sponsor)))
        .entry(ServerWordPlace::InboxTail, |input| {
            input.inbox_released.then(|| format!("Open {}/inbox?namespace={} to read them.", input.host, input.namespace_id))
        })
        .entry(ServerWordPlace::JoinPromptConnectLine, |input| Some(format!("{} connects from its vendor's network. {} must be reachable over public HTTPS, or use a coding tool on your network.", input.tool, input.host)))
        .entry(ServerWordPlace::SponsorOnlyAgentControl, |input| {
            let space = input.space.as_ref().map(|space|format!(" from {space}")).unwrap_or_default();
            Some(format!("Ask {} or your organization administrator to {} {}{space}.", input.sponsor, input.action, input.agent))
        })
        .entry(ServerWordPlace::DepartedSponsorBringBack, |input| Some(format!("An organization administrator can invite {} back to {}.", input.sponsor, input.tenant)))
}
