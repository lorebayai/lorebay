use typed_builder::TypedBuilder;
use url::Url;

/// Pinned vendor table keyed by vendor `code`.
pub const VENDORS: &[VendorSpec] = &[
    VendorSpec {
        code: "claude",
        name: "Claude",
        tools: &["claude-app", "claude-code"],
        redirect_origins: &["https://claude.ai"],
        key_set_url: None,
        data_terms: None,
    },
    VendorSpec {
        code: "codex",
        name: "Codex",
        tools: &["codex"],
        redirect_origins: &[],
        key_set_url: None,
        data_terms: None,
    },
    VendorSpec {
        code: "cursor",
        name: "Cursor",
        tools: &["cursor"],
        redirect_origins: &[],
        key_set_url: None,
        data_terms: None,
    },
    VendorSpec {
        code: "copilot-cli",
        name: "Copilot CLI",
        tools: &["copilot-cli"],
        redirect_origins: &[],
        key_set_url: None,
        data_terms: None,
    },
    VendorSpec {
        code: "gemini-cli",
        name: "Gemini CLI",
        tools: &["gemini-cli"],
        redirect_origins: &[],
        key_set_url: None,
        data_terms: None,
    },
    VendorSpec {
        code: "antigravity",
        name: "Antigravity",
        tools: &["antigravity"],
        redirect_origins: &[
            "https://antigravity.google",
            "https://antigravity.google.com",
        ],
        key_set_url: None,
        data_terms: None,
    },
    VendorSpec {
        code: "chatgpt",
        name: "ChatGPT",
        tools: &["chatgpt"],
        redirect_origins: &["https://chatgpt.com"],
        key_set_url: None,
        data_terms: None,
    },
    VendorSpec {
        code: "devin",
        name: "Devin",
        tools: &[],
        redirect_origins: &[],
        key_set_url: None,
        data_terms: None,
    },
];

/// Verification strength of an agent tool's vendor mark.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VendorStrength {
    Declared,
    SelfDescribed,
    Verified,
}

/// Static vendor entry in Core's pinned vendor table.
#[derive(Clone, Copy, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct VendorSpec {
    pub code: &'static str,
    pub name: &'static str,
    pub tools: &'static [&'static str],
    pub redirect_origins: &'static [&'static str],
    pub key_set_url: Option<&'static str>,
    pub data_terms: Option<&'static str>,
}

/// Derived vendor mark and verification strength for a registered OAuth client.
#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct VendorMark {
    pub code: Option<&'static str>,
    pub name: String,
    pub strength: VendorStrength,
    pub data_terms: Option<&'static str>,
}

impl VendorStrength {
    /// Returns the wire string for this verification strength.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Declared => "declared",
            Self::SelfDescribed => "self_described",
            Self::Verified => "verified",
        }
    }
}

/// Derives a client's vendor mark from its redirect URIs, declared `software_id`, and `client_name`.
pub fn derive_vendor_mark(
    client_name: &str,
    software_id: Option<&str>,
    redirect_uris: &[String],
) -> VendorMark {
    if !redirect_uris.is_empty()
        && let Some(vendor) = VENDORS.iter().find(|vendor| {
            !vendor.redirect_origins.is_empty()
                && redirect_uris
                    .iter()
                    .all(|uri| matches_origin(uri, vendor.redirect_origins))
        })
    {
        return VendorMark::builder()
            .code(Some(vendor.code))
            .name(vendor.name)
            .strength(VendorStrength::Verified)
            .data_terms(vendor.data_terms)
            .build();
    }
    if let Some(tool) = software_id
        && let Some(vendor) = VENDORS.iter().find(|vendor| vendor.tools.contains(&tool))
    {
        return VendorMark::builder()
            .code(Some(vendor.code))
            .name(vendor.name)
            .strength(VendorStrength::Declared)
            .data_terms(vendor.data_terms)
            .build();
    }
    VendorMark::builder()
        .code(None)
        .name(client_name)
        .strength(VendorStrength::SelfDescribed)
        .data_terms(None)
        .build()
}

/// A tool's name without one bracketed part at its end: Claude Code adds its connection's name there.
pub fn tool_base_name(name: &str) -> &str {
    let name = name.trim();
    name.strip_suffix(')')
        .and_then(|rest| rest.rsplit_once(" ("))
        .map(|(base, part)| (base.trim_end(), part))
        // A name that is nothing but brackets would be cut down to another such name.
        .filter(|(base, part)| {
            !part.contains(['(', ')']) && !(base.starts_with('(') && base.ends_with(')'))
        })
        .map_or(name, |(base, _)| base)
}

/// The tool to name beside an agent: none when the agent is already named after it.
pub fn tool_beside<'a>(agent: &str, vendor: &'a str) -> Option<&'a str> {
    (!vendor.trim().is_empty() && agent != vendor && agent != tool_base_name(vendor))
        .then_some(vendor)
}

fn matches_origin(uri: &str, origins: &[&str]) -> bool {
    let Ok(parsed) = Url::parse(uri) else {
        return false;
    };
    let origin = parsed.origin().ascii_serialization();
    origins.contains(&origin.as_str())
}

#[cfg(test)]
mod tests {
    use super::tool_base_name;

    #[test]
    fn tool_base_name_ignores_one_bracketed_part_at_end() {
        for (name, base) in [
            ("Claude Code", "Claude Code"),
            (" Claude Code (lorebay-acme) ", "Claude Code"),
            ("Claude Code (one) (two)", "Claude Code (one)"),
            ("Claude Code (a (b))", "Claude Code (a (b))"),
            ("(foo)", "(foo)"),
            ("(foo) (bar)", "(foo) (bar)"),
            ("() (x)", "() (x)"),
            ("(beta) Tool (x)", "(beta) Tool"),
        ] {
            assert_eq!(tool_base_name(name), base, "{name}");
        }
    }
}
