use lorebay_messages::{Message, Value, message};
use serde_json::{Map, Value as JsonValue};

use crate::entity::{space_person_request, space_request_relay};
use crate::{messages, tool_beside};

/// How a decision reached Lorebay, as answers word and code it.
pub(super) enum DecisionChannel {
    CliSignIn {
        device: Option<String>,
    },
    CliToken {
        name: String,
    },
    Form {
        tool: String,
    },
    Relay {
        in_chat: bool,
        agent: String,
        vendor: String,
    },
    StepUp {
        tool: Option<String>,
    },
    Web,
}

impl DecisionChannel {
    /// The channel a decision's columns name; a relayed one is told from its relay instead.
    pub(super) fn stored(channel: Option<&str>, device: Option<&str>, tool: Option<&str>) -> Self {
        match channel {
            Some("cli_token") => Self::CliToken {
                name: device.unwrap_or_default().into(),
            },
            Some("web") => Self::Web,
            Some("step_up") => Self::StepUp {
                tool: tool.map(str::to_owned),
            },
            _ => Self::CliSignIn {
                device: device.map(str::to_owned),
            },
        }
    }

    pub(super) fn of_request(row: &space_person_request::Model) -> Self {
        Self::stored(
            row.decided_channel.as_deref(),
            row.decided_device.as_deref(),
            row.decided_tool.as_deref(),
        )
    }

    pub(super) fn relayed(relay: &space_request_relay::Model, agent: &str) -> Self {
        if relay.channel == "form" {
            return Self::Form {
                tool: relay.tool_name.clone(),
            };
        }
        Self::Relay {
            in_chat: relay.channel == "chat_relay",
            agent: agent.to_owned(),
            vendor: relay.vendor_name.clone(),
        }
    }

    /// Such as "on the web" or "in chat, relayed by Juno (Claude)".
    pub(super) fn message(&self) -> Message {
        let text = |value: &String| Value::Text(value.clone());
        match self {
            Self::CliSignIn {
                device: Some(device),
            } => message!(
                messages,
                "request-channel-cli-device",
                device = text(device)
            ),
            Self::CliSignIn { device: None } => message!(messages, "request-channel-cli"),
            Self::CliToken { name } => {
                message!(messages, "request-channel-cli-token", token = text(name))
            }
            Self::Form { tool } => message!(messages, "request-channel-form", tool = text(tool)),
            Self::Relay {
                in_chat: true,
                agent,
                vendor,
            } => message!(
                messages,
                "request-channel-chat-relay",
                agent = relayer(agent, vendor)
            ),
            Self::Relay {
                in_chat: false,
                agent,
                vendor,
            } => message!(
                messages,
                "request-channel-cli-relay",
                agent = relayer(agent, vendor)
            ),
            Self::StepUp { tool: Some(tool) } => {
                message!(messages, "request-channel-step-up-tool", tool = text(tool))
            }
            Self::StepUp { tool: None } => message!(messages, "request-channel-step-up"),
            Self::Web => message!(messages, "request-channel-web"),
        }
    }

    pub(super) fn code(&self) -> &'static str {
        match self {
            Self::CliSignIn { .. } => "cli_sign_in",
            Self::CliToken { .. } => "cli_token",
            Self::Form { .. } => "form",
            Self::Relay { in_chat: true, .. } => "chat_relay",
            Self::Relay { in_chat: false, .. } => "cli_relay",
            Self::StepUp { .. } => "step_up",
            Self::Web => "web",
        }
    }

    pub(super) fn values(&self) -> Map<String, JsonValue> {
        // The words may leave the tool out, and clients still read both names.
        if let Self::Relay { agent, vendor, .. } = self {
            return Map::from_iter([
                ("agent".to_owned(), agent.as_str().into()),
                ("vendor".to_owned(), vendor.as_str().into()),
            ]);
        }
        self.message().values().unwrap_or_default()
    }
}

fn relayer(agent: &str, vendor: &str) -> Value {
    let name = Value::Text(agent.to_owned());
    match tool_beside(agent, vendor) {
        Some(tool) => Value::Message(message!(
            messages,
            "request-channel-relayer",
            agent = name,
            vendor = Value::Text(tool.to_owned())
        )),
        None => name,
    }
}
