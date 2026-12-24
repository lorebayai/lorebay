use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::io;
use std::path::PathBuf;

use lorebay_config::{Checks, SectionSources, SectionsError, comma_list, load_sections};
use lorebay_types::Secret;
use serde::Deserialize;
use tempfile::TempDir;

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Settings {
    database_url: Option<Secret<String>>,
    http: Http,
    telemetry: Telemetry,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Http {
    #[serde(deserialize_with = "comma_list")]
    trusted_proxies: Vec<String>,
    body_limit: u32,
}

#[derive(Debug, Deserialize)]
#[serde(default)]
struct Telemetry {
    log_filter: String,
    export_interval_ms: u64,
}

impl Default for Telemetry {
    fn default() -> Self {
        Self {
            log_filter: "info".into(),
            export_interval_ms: 10_000,
        }
    }
}

#[derive(Debug, Deserialize)]
struct LoggingSettings {
    logs: Logs,
}

#[derive(Debug, Deserialize, Eq, PartialEq)]
struct Logs {
    format: Format,
    store: Store,
}

#[derive(Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Format {
    Json,
    Text,
}

#[derive(Debug, Deserialize, Eq, PartialEq)]
struct Store {
    kind: StoreKind,
    path: Option<String>,
    bucket: Option<String>,
}

#[derive(Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
enum StoreKind {
    Files,
    S3,
}

#[test]
fn load_sections_applies_sources_in_order() -> Result<(), Box<dyn Error>> {
    let directory = TempDir::new()?;
    let mut sources = layered_sources(&directory)?;

    let settings = load_sections::<Settings>(&sources)?.settings;
    assert_eq!(settings.http.body_limit, 20, "dotenv can override the file");
    assert_eq!(
        settings.http.trusted_proxies,
        ["10.0.0.1"],
        "the file can supply a list"
    );
    assert_eq!(
        settings.telemetry.log_filter, "debug",
        "environment has final precedence"
    );
    assert_eq!(
        settings.telemetry.export_interval_ms, 10_000,
        "absent fields use their serde defaults"
    );
    assert!(
        !format!("{settings:?}").contains("u:p,1"),
        "settings can be inspected without exposing credentials"
    );
    assert_eq!(
        settings
            .database_url
            .expect("environment can supply the connection URL")
            .expose(),
        "postgres://u:p,1@h/db",
        "scalar strings can contain commas"
    );
    let debug = format!("{sources:?}");
    assert!(
        debug.contains("LOREBAY__DATABASE_URL"),
        "variable names help diagnose configuration"
    );
    assert!(
        !debug.contains("u:p,1"),
        "source diagnostics protect credentials"
    );

    sources.environment.insert(
        "LOREBAY__HTTP__TRUSTED_PROXIES".into(),
        "10.0.0.0/8, 192.168.1.1".into(),
    );
    let settings = load_sections::<Settings>(&sources)?.settings;
    assert_eq!(
        settings.http.trusted_proxies,
        ["10.0.0.0/8", "192.168.1.1"],
        "spaces around separators are incidental"
    );

    sources
        .environment
        .insert("LOREBAY__HTTP__TRUSTED_PROXIES".into(), String::new());
    let settings = load_sections::<Settings>(&sources)?.settings;
    assert!(
        settings.http.trusted_proxies.is_empty(),
        "an empty override clears the file's list"
    );
    Ok(())
}

#[test]
fn load_sections_refuses_unknown_key_in_known_section() -> io::Result<()> {
    let sources = with_environment([("LOREBAY__HTTP__BOGUS", "1")]);
    let loaded = load_sections::<Settings>(&sources).expect("sources load");
    let error = Checks::new(loaded.unknown)
        .finish()
        .expect_err("typos in supported sections need correction");
    assert!(
        matches!(&error, SectionsError::Problems(problems) if problems.iter().any(|p| p.key() == "http.bogus")),
        "an operator can locate the offending variable: {error}"
    );

    let directory = TempDir::new()?;
    let json_file = write_file(
        &directory,
        "settings.json",
        r#"{"telemetry": {"bogus": true}}"#,
    )?;
    let sources = SectionSources::builder()
        .env_prefix("LOREBAY")
        .json_file(Some(json_file))
        .build();
    let loaded = load_sections::<Settings>(&sources).expect("sources load");
    let error = Checks::new(loaded.unknown)
        .finish()
        .expect_err("the same key rules apply to files");
    assert!(
        matches!(&error, SectionsError::Problems(problems) if problems.iter().any(|p| p.key() == "telemetry.bogus")),
        "an operator can locate the offending field: {error}"
    );
    Ok(())
}

#[test]
fn load_sections_lists_every_unknown_key() -> io::Result<()> {
    let directory = TempDir::new()?;
    let json_file = write_file(
        &directory,
        "settings.json",
        r#"{"http": {"bogus": 1}, "refhost": {"color": "blue"}}"#,
    )?;
    let sources = SectionSources::builder()
        .env_prefix("LOREBAY")
        .json_file(Some(json_file))
        .environment(BTreeMap::from([
            ("LOREBAY__STRAY".into(), "1".into()),
            ("LOREBAY_HOME".into(), "/tmp/ignored".into()),
        ]))
        .build();
    let loaded = load_sections::<Settings>(&sources).expect("sources load");
    assert_eq!(loaded.unknown, ["http.bogus", "refhost", "stray"]);
    let error = Checks::new(loaded.unknown)
        .finish()
        .expect_err("unknown keys are refused");
    let message = error.to_string();
    assert!(message.contains("http.bogus isn't a setting."), "{message}");
    assert!(message.contains("refhost isn't a setting."), "{message}");
    assert!(message.contains("stray isn't a setting."), "{message}");
    assert!(!message.contains("LOREBAY_HOME"), "{message}");
    Ok(())
}

#[test]
fn load_sections_refuses_invalid_value_naming_its_key() {
    let sources = with_environment([("LOREBAY__HTTP__BODY_LIMIT", "abc")]);
    let error =
        load_sections::<Settings>(&sources).expect_err("a body limit must have the expected type");

    assert!(
        matches!(&error, SectionsError::Invalid { key, .. } if key == "http.body_limit"),
        "an operator can locate the invalid field"
    );
    assert!(
        !error.to_string().contains("abc"),
        "invalid inputs can contain secrets"
    );
}

#[test]
fn load_sections_reads_a_choice_as_a_kind_struct() {
    let mut sources = with_environment([
        ("LOREBAY__LOGS__FORMAT", "json"),
        ("LOREBAY__LOGS__STORE__KIND", "files"),
        ("LOREBAY__LOGS__STORE__PATH", "/x"),
    ]);
    let settings = load_sections::<LoggingSettings>(&sources)
        .expect("logging can select a format and a storage destination through the environment")
        .settings;
    assert_eq!(
        settings.logs,
        Logs {
            format: Format::Json,
            store: Store {
                kind: StoreKind::Files,
                path: Some("/x".into()),
                bucket: None,
            },
        },
        "logging needs the selected format and destination"
    );

    let invalid_enum = |variable: &str, value: &str| {
        let mut sources = sources.clone();
        sources.environment.insert(variable.into(), value.into());
        let error = load_sections::<LoggingSettings>(&sources)
            .expect_err("each enum has a closed set of choices");
        assert!(
            !format!("{error} {error:?}").contains(value),
            "invalid inputs can contain secrets"
        );
        error
    };
    assert!(
        matches!(invalid_enum("LOREBAY__LOGS__FORMAT", "xml"), SectionsError::Invalid { key, .. } if key == "logs.format"),
        "an operator can locate the invalid format"
    );
    assert!(
        matches!(invalid_enum("LOREBAY__LOGS__STORE__KIND", "ftp"), SectionsError::Invalid { key, .. } if key == "logs.store.kind"),
        "an operator can locate the invalid storage configuration"
    );

    sources
        .environment
        .insert("LOREBAY__LOGS__STORE__BOGUS".into(), "1".into());
    let loaded = load_sections::<LoggingSettings>(&sources).expect("sources load");
    let error = Checks::new(loaded.unknown)
        .finish()
        .expect_err("typos in the storage settings need correction");
    assert!(
        matches!(error, SectionsError::Problems(problems) if problems.iter().any(|p| p.key() == "logs.store.bogus")),
        "an operator can locate the offending field"
    );
}

fn with_environment<const N: usize>(values: [(&str, &str); N]) -> SectionSources {
    SectionSources::builder()
        .env_prefix("LOREBAY")
        .environment(
            values
                .into_iter()
                .map(|(key, value)| (key.into(), value.into()))
                .collect::<BTreeMap<_, _>>(),
        )
        .build()
}

fn layered_sources(directory: &TempDir) -> io::Result<SectionSources> {
    let json_file = write_file(
        directory,
        "settings.json",
        r#"{"http": {"body_limit": 10, "trusted_proxies": ["10.0.0.1"]}, "telemetry": {"log_filter": "warn"}}"#,
    )?;
    let dotenv_file = write_file(directory, "settings.env", "LOREBAY__HTTP__BODY_LIMIT=20")?;
    Ok(SectionSources::builder()
        .env_prefix("LOREBAY")
        .json_file(Some(json_file))
        .dotenv_file(Some(dotenv_file))
        .environment(BTreeMap::from([
            ("LOREBAY__TELEMETRY__LOG_FILTER".into(), "debug".into()),
            (
                "LOREBAY__DATABASE_URL".into(),
                "postgres://u:p,1@h/db".into(),
            ),
        ]))
        .build())
}

fn write_file(directory: &TempDir, name: &str, content: &str) -> io::Result<PathBuf> {
    let path = directory.path().join(name);
    fs::write(&path, content)?;
    Ok(path)
}
