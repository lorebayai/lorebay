use lorebay_types::Secret;

#[test]
fn secret_prints_redacted() {
    let secret = Secret::from("hunter2".to_owned());
    assert_eq!(format!("{secret:?}"), "[redacted]");
    assert_eq!(format!("{secret}"), "[redacted]");
    assert_eq!(secret.expose(), "hunter2");
    assert_eq!(
        serde_json::to_string(&secret).unwrap(),
        "\"hunter2\"",
        "the credentials file stores the value"
    );
}
