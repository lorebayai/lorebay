use lorebay_core::{VENDORS, VendorMark, VendorStrength, derive_vendor_mark};

#[test]
fn derive_vendor_mark_returns_expected_marks_across_strengths() {
    assert_eq!(VENDORS.len(), 8);
    let cases = [
        (
            "ChatGPT App",
            Some("claude-code"),
            vec!["https://chatgpt.com/callback".to_owned()],
            expected_mark(Some("chatgpt"), "ChatGPT", VendorStrength::Verified),
            "verified",
        ),
        (
            "Claude Code",
            Some("claude-code"),
            vec!["http://127.0.0.1:46137/callback".to_owned()],
            expected_mark(Some("claude"), "Claude", VendorStrength::Declared),
            "declared",
        ),
        (
            "Google Antigravity",
            None,
            vec!["https://antigravity.google.com/oauth-callback".to_owned()],
            expected_mark(Some("antigravity"), "Antigravity", VendorStrength::Verified),
            "verified",
        ),
        (
            "Mixed Redirect ChatGPT",
            Some("chatgpt"),
            vec![
                "https://chatgpt.com/callback".to_owned(),
                "http://127.0.0.1:46137/callback".to_owned(),
            ],
            expected_mark(Some("chatgpt"), "ChatGPT", VendorStrength::Declared),
            "declared",
        ),
        (
            "Mixed Redirect Custom",
            None,
            vec![
                "https://chatgpt.com/callback".to_owned(),
                "http://127.0.0.1:46137/callback".to_owned(),
            ],
            expected_mark(None, "Mixed Redirect Custom", VendorStrength::SelfDescribed),
            "self_described",
        ),
        (
            "Claude",
            Some("devin"),
            vec!["https://chatgpt.com.evil.example/callback".to_owned()],
            expected_mark(None, "Claude", VendorStrength::SelfDescribed),
            "self_described",
        ),
    ];

    for (client_name, software_id, redirect_uris, expected, expected_wire) in cases {
        let mark = derive_vendor_mark(client_name, software_id, &redirect_uris);
        assert_eq!(mark, expected);
        assert_eq!(mark.strength.as_str(), expected_wire);
    }
}

fn expected_mark(code: Option<&'static str>, name: &str, strength: VendorStrength) -> VendorMark {
    VendorMark::builder()
        .code(code)
        .name(name)
        .strength(strength)
        .data_terms(None)
        .build()
}
