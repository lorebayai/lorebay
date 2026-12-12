use url::Url;

/// Verification strength of an agent tool's vendor mark.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VendorStrength {
    Declared,
    SelfDescribed,
    Verified,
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

/// Static vendor entry in Core's pinned vendor table.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct VendorSpec {
    pub code: &'static str,
    pub name: &'static str,
    pub tools: &'static [&'static str],
    pub redirect_origins: &'static [&'static str],
    pub key_set_url: Option<&'static str>,
    pub data_terms: Option<&'static str>,
}

/// Derived vendor mark and verification strength for a registered OAuth client.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VendorMark {
    pub code: Option<&'static str>,
    pub name: String,
    pub strength: VendorStrength,
    pub data_terms: Option<&'static str>,
}

/// Pinned vendor table keyed by vendor `code`.
pub const VENDORS: &[VendorSpec] = &[
    VendorSpec {
        code: "claude",
        name: "Claude",
        tools: &["claude-app", "claude-code"],
        redirect_origins: &[],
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

/// Looks up a known vendor entry by `code`.
pub fn vendor_by_code(code: &str) -> Option<&'static VendorSpec> {
    VENDORS.iter().find(|vendor| vendor.code == code)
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
        return VendorMark {
            code: Some(vendor.code),
            name: vendor.name.to_owned(),
            strength: VendorStrength::Verified,
            data_terms: vendor.data_terms,
        };
    }
    if let Some(tool) = software_id
        && let Some(vendor) = VENDORS.iter().find(|vendor| vendor.tools.contains(&tool))
    {
        return VendorMark {
            code: Some(vendor.code),
            name: vendor.name.to_owned(),
            strength: VendorStrength::Declared,
            data_terms: vendor.data_terms,
        };
    }
    VendorMark {
        code: None,
        name: client_name.to_owned(),
        strength: VendorStrength::SelfDescribed,
        data_terms: None,
    }
}

fn matches_origin(uri: &str, origins: &[&str]) -> bool {
    let Ok(parsed) = Url::parse(uri) else {
        return false;
    };
    let origin = parsed.origin().ascii_serialization();
    origins.contains(&origin.as_str())
}
