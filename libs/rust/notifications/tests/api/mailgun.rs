use std::env::current_exe;
use std::process::Command;
use std::str;
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result, bail, ensure};
use httpdate::{fmt_http_date, parse_http_date};
use lorebay_notifications::{
    Channel, Delivery, EmailClass, EmailSettings, InlineImage, MailgunNotifier, Notifier,
    NotifierAdapter, NotifierConfig, RenderedEmail,
};
use serde_json::json;
use tokio::task::spawn_blocking;
use wiremock::matchers::{basic_auth, method, path};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

#[tokio::test]
async fn mailgun_delivers_from_class_identity() -> Result<()> {
    let server = MockServer::start().await;
    let notifier = configured_notifier(&server)?;
    let capabilities = notifier.capabilities();
    assert_eq!(capabilities.channels, [Channel::Email]);
    assert_eq!(notifier.channels(), capabilities.channels);
    assert_eq!(
        capabilities.classes,
        [
            EmailClass::Activity,
            EmailClass::Security,
            EmailClass::Transactional
        ],
    );

    for (class, from, domain, key, unsubscribe) in [
        (
            EmailClass::Activity,
            "Lorebay <updates@updates.example.test>",
            "updates.example.test",
            "key-updates",
            Some(UNSUBSCRIBE),
        ),
        (
            EmailClass::Security,
            SECURITY_FROM,
            "alerts.example.test",
            SECURITY_KEY,
            None,
        ),
        (
            EmailClass::Transactional,
            "Lorebay <receipts@receipts.example.test>",
            "receipts.example.test",
            "key-receipts",
            None,
        ),
    ] {
        Mock::given(method("POST"))
            .and(path(format!("/v3/{domain}/messages")))
            .and(basic_auth("api", key))
            .respond_with(receipt())
            .expect(1)
            .mount(&server)
            .await;
        let email = email_from(&notifier, class, unsubscribe)?;
        assert_eq!(email.from, from);
        assert_eq!(
            notifier.deliver(&email).await,
            Delivery::Sent {
                message: Some(MESSAGE_ID.into())
            },
            "the provider accepts only the configured domain and key for this class",
        );
        let sent = requests(&server).await?;
        assert_eq!(sent.len(), 1);
        assert_form(&sent[0], from, unsubscribe)?;
        server.verify().await;
        server.reset().await;
    }
    Ok(())
}

#[tokio::test]
async fn mailgun_delivers_directly_when_http_proxy_is_configured() -> Result<()> {
    let proxy = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(502))
        .mount(&proxy)
        .await;
    let binary = current_exe()?;
    let proxy_url = proxy.uri();
    let output = spawn_blocking(move || {
        Command::new(binary)
            .args(["--exact", "mailgun::mailgun_delivers_from_class_identity"])
            .env("HTTP_PROXY", proxy_url)
            .env("NO_PROXY", "")
            .env_remove("http_proxy")
            .env_remove("no_proxy")
            .env_remove("REQUEST_METHOD")
            .output()
    })
    .await??;

    assert_eq!(
        requests(&proxy).await?.len(),
        0,
        "credentials and email sent over loopback HTTP must stay on the direct connection"
    );
    ensure!(
        output.status.success(),
        "the configured relay must still accept the email with an inherited proxy"
    );
    ensure!(
        String::from_utf8_lossy(&output.stdout).contains("1 passed; 0 failed"),
        "the child must exercise the wire delivery scenario"
    );
    Ok(())
}

#[tokio::test]
async fn mailgun_omits_incomplete_senders() -> Result<()> {
    let server = MockServer::start().await;
    let incomplete = NotifierConfig {
        activity_from: Some("not-an-address".into()),
        activity_key: Some("key-updates".to_owned().into()),
        transactional_from: Some("receipts@receipts.example.test".into()),
        ..security_config(&server)?
    };
    let notifier = MailgunNotifier::new(&incomplete, &EmailSettings::default())?;
    assert_eq!(notifier.capabilities().classes, [EmailClass::Security]);
    assert_eq!(notifier.from(EmailClass::Activity), None);
    assert_eq!(notifier.from(EmailClass::Transactional), None);
    for class in [EmailClass::Activity, EmailClass::Transactional] {
        let mut email = email_from(&notifier, EmailClass::Security, None)?;
        email.class = class;
        assert_eq!(notifier.deliver(&email).await, rejected_envelope());
    }
    assert!(
        requests(&server).await?.is_empty(),
        "a missing class cannot use another class's credentials"
    );

    mount_security(&server, receipt()).await;
    let email = email_from(&notifier, EmailClass::Security, None)?;
    assert_eq!(
        notifier.deliver(&email).await,
        Delivery::Sent {
            message: Some(MESSAGE_ID.into())
        }
    );
    for config in [
        NotifierConfig {
            mailgun_api_url: Some("https://mailgun.example.test/?invalid=1".parse()?),
            ..security_config(&server)?
        },
        NotifierConfig {
            adapter: NotifierAdapter::Mailgun,
            ..NotifierConfig::default()
        },
    ] {
        let disabled = MailgunNotifier::new(&config, &EmailSettings::default())?;
        assert!(
            disabled.channels().is_empty(),
            "Email requires a usable sender"
        );
        let capabilities = disabled.capabilities();
        assert!(capabilities.channels.is_empty());
        assert!(capabilities.classes.is_empty());
    }
    Ok(())
}

#[tokio::test]
async fn mailgun_rejects_mismatched_from() -> Result<()> {
    let server = MockServer::start().await;
    let notifier = configured_notifier(&server)?;
    let mut email = email_from(&notifier, EmailClass::Activity, None)?;
    email.class = EmailClass::Security;

    assert_eq!(notifier.deliver(&email).await, rejected_envelope());
    assert!(
        requests(&server).await?.is_empty(),
        "a valid From for Activity cannot accompany a Security request"
    );
    Ok(())
}

#[tokio::test]
async fn mailgun_settles_accepted_email_when_receipt_varies() -> Result<()> {
    let server = MockServer::start().await;
    let notifier = configured_notifier(&server)?;
    let email = email_from(&notifier, EmailClass::Security, None)?;
    let at_limit = "é".repeat(256);
    for (response, id) in [
        (
            ResponseTemplate::new(200).set_body_json(json!({"id": at_limit, "message": "Queued"})),
            Some(at_limit),
        ),
        (
            ResponseTemplate::new(200)
                .set_body_json(json!({"id": "x".repeat(257), "message": "Queued"})),
            None,
        ),
        (
            ResponseTemplate::new(200).set_body_json(json!({"id": "x\0y", "message": "Queued"})),
            None,
        ),
        (
            ResponseTemplate::new(200).set_body_json(json!({"message": "Queued"})),
            None,
        ),
        (
            ResponseTemplate::new(200).set_body_raw(b"{\"id\":\"\xff\"}", "application/json"),
            None,
        ),
        (ResponseTemplate::new(200).set_body_string("{"), None),
    ] {
        mount_security(&server, response).await;
        assert_eq!(
            notifier.deliver(&email).await,
            Delivery::Sent { message: id },
            "a receipt with an unusable ID cannot make an accepted send eligible for another attempt"
        );
        server.verify().await;
        server.reset().await;
    }
    let oversized = ResponseTemplate::new(200)
        .set_body_json(json!({"id": MESSAGE_ID, "message": " ".repeat(65_536)}));
    mount_security(&server, oversized.clone()).await;
    let fixed = notifier.deliver(&email).await;
    server.verify().await;
    server.reset().await;
    mount_security(
        &server,
        oversized.insert_header("Transfer-Encoding", "chunked"),
    )
    .await;
    let chunked = notifier.deliver(&email).await;
    server.verify().await;
    assert_eq!(
        [fixed, chunked],
        [
            Delivery::Sent { message: None },
            Delivery::Sent { message: None }
        ],
        "An oversized receipt still settles the email, with or without a declared length"
    );
    Ok(())
}

#[tokio::test]
async fn mailgun_retries_transient_statuses() -> Result<()> {
    let server = MockServer::start().await;
    let notifier = configured_notifier(&server)?;
    let email = email_from(&notifier, EmailClass::Security, None)?;
    for status in [401, 403, 404, 503, 302, 201] {
        let response = ResponseTemplate::new(status)
            .insert_header("Location", "/unexpected")
            .set_body_json(json!({"message": "rejected address member@example.test"}));
        mount_security(&server, response).await;
        assert_eq!(
            notifier.deliver(&email).await,
            Delivery::Retry {
                wait: None,
                status: Some(status)
            }
        );
        assert_eq!(
            requests(&server).await?.len(),
            1,
            "the provider's redirect cannot result in another HTTP request"
        );
        server.verify().await;
        server.reset().await;
    }
    Ok(())
}

#[tokio::test]
async fn mailgun_fails_when_provider_rejects_message() -> Result<()> {
    let server = MockServer::start().await;
    let notifier = configured_notifier(&server)?;
    let email = email_from(&notifier, EmailClass::Security, None)?;
    mount_security(
        &server,
        ResponseTemplate::new(422)
            .set_body_json(json!({"message": "rejected address member@example.test"})),
    )
    .await;

    assert_eq!(
        notifier.deliver(&email).await,
        Delivery::Failed {
            reason: "provider_rejected".into(),
            status: Some(422)
        },
        "only the safe reason code and status may reach the caller"
    );
    Ok(())
}

#[tokio::test]
async fn mailgun_retries_after_delay() -> Result<()> {
    let server = MockServer::start().await;
    let notifier = configured_notifier(&server)?;
    let email = email_from(&notifier, EmailClass::Security, None)?;
    mount_security(
        &server,
        ResponseTemplate::new(429).insert_header("Retry-After", "120"),
    )
    .await;
    assert_eq!(
        notifier.deliver(&email).await,
        Delivery::Retry {
            wait: Some(Duration::from_secs(120)),
            status: Some(429)
        },
        "the provider's delay sets the earliest next attempt"
    );
    Ok(())
}

#[tokio::test]
async fn mailgun_retries_after_delay_over_sending_limit() -> Result<()> {
    let server = MockServer::start().await;
    let notifier = configured_notifier(&server)?;
    let email = email_from(&notifier, EmailClass::Security, None)?;
    mount_security(
        &server,
        ResponseTemplate::new(420).insert_header("Retry-After", "120"),
    )
    .await;
    assert_eq!(
        notifier.deliver(&email).await,
        Delivery::Retry {
            wait: Some(Duration::from_secs(120)),
            status: Some(420)
        },
        "a sending limit delays the email instead of losing it"
    );
    Ok(())
}

#[tokio::test]
async fn mailgun_retries_after_http_date() -> Result<()> {
    let server = MockServer::start().await;
    let notifier = configured_notifier(&server)?;
    let email = email_from(&notifier, EmailClass::Security, None)?;
    let header = fmt_http_date(SystemTime::now() + Duration::from_secs(120));
    let deadline = parse_http_date(&header)?;
    mount_security(
        &server,
        ResponseTemplate::new(429).insert_header("Retry-After", header.as_str()),
    )
    .await;

    let before = SystemTime::now();
    let result = notifier.deliver(&email).await;
    let after = SystemTime::now();
    let Delivery::Retry {
        wait: Some(wait),
        status: Some(429),
    } = result
    else {
        bail!("a dated rate limit must carry the provider's wait");
    };
    assert!(
        (before + wait..=after + wait).contains(&deadline),
        "the delay needs to resolve to the exact HTTP-date deadline"
    );
    Ok(())
}

const MESSAGE_ID: &str = "<accepted@provider.example.test>";
const SECURITY_FROM: &str = "Lorebay <security@alerts.example.test>";
const SECURITY_KEY: &str = "key-alerts";
const UNSUBSCRIBE: &str = "https://app.example.test/notifications/unsubscribe?token=fake";

fn assert_form(request: &Request, from: &str, unsubscribe: Option<&str>) -> Result<()> {
    let content_type = request.headers["content-type"].to_str()?;
    let boundary = content_type
        .strip_prefix("multipart/form-data; boundary=")
        .context("the Mailgun API reads a multipart form")?;
    let marker = format!("--{boundary}");
    let body = str::from_utf8(&request.body)?;
    let mut parts: Vec<_> = body.split(&marker).collect();
    assert_eq!(parts.remove(0), "");
    assert_eq!(parts.pop(), Some("--\r\n"));

    for (name, value) in [
        ("from", from),
        ("to", "member@example.test"),
        ("subject", "Your update"),
        ("text", "Read your update."),
        ("html", "<p>Read your update.</p>"),
        ("o:tracking", "no"),
        ("o:tracking-clicks", "no"),
        ("o:tracking-opens", "no"),
    ] {
        assert_part(&mut parts, name, value)?;
    }
    let inline = "\r\nContent-Disposition: form-data; name=\"inline\"; filename=\"logo.png\"\r\n\
                  Content-Type: image/png\r\n\r\npng\r\n";
    let index = parts
        .iter()
        .position(|part| *part == inline)
        .context("the image the HTML addresses travels inline with the message")?;
    parts.swap_remove(index);
    if let Some(url) = unsubscribe {
        assert_part(&mut parts, "h:List-Unsubscribe", &format!("<{url}>"))?;
        assert_part(
            &mut parts,
            "h:List-Unsubscribe-Post",
            "List-Unsubscribe=One-Click",
        )?;
    }
    assert!(
        parts.is_empty(),
        "no extra fields may change Mailgun's handling of the email"
    );
    Ok(())
}

fn assert_part(parts: &mut Vec<&str>, name: &str, value: &str) -> Result<()> {
    let expected =
        format!("\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n");
    let index = parts
        .iter()
        .position(|part| *part == expected)
        .with_context(|| format!("the provider reads {name} as a distinct multipart field"))?;
    parts.swap_remove(index);
    Ok(())
}

fn configured_notifier(server: &MockServer) -> Result<MailgunNotifier> {
    let config = NotifierConfig {
        activity_from: Some("updates@updates.example.test".into()),
        activity_key: Some("key-updates".to_owned().into()),
        transactional_from: Some("receipts@receipts.example.test".into()),
        transactional_key: Some("key-receipts".to_owned().into()),
        ..security_config(server)?
    };
    Ok(MailgunNotifier::new(&config, &EmailSettings::default())?)
}

fn email_from(
    notifier: &dyn Notifier,
    class: EmailClass,
    unsubscribe: Option<&str>,
) -> Result<RenderedEmail> {
    Ok(RenderedEmail::builder()
        .class(class)
        .from(
            notifier
                .from(class)
                .context("the class must offer a From to its renderer")?,
        )
        .to("member@example.test")
        .subject("Your update")
        .text("Read your update.")
        .html("<p>Read your update.</p>")
        .unsubscribe(unsubscribe.map(str::parse).transpose()?)
        .inline_images(vec![
            InlineImage::builder()
                .name("logo.png")
                .png(b"png".as_slice())
                .build(),
        ])
        .build())
}

async fn mount_security(server: &MockServer, response: ResponseTemplate) {
    Mock::given(method("POST"))
        .and(path("/v3/alerts.example.test/messages"))
        .and(basic_auth("api", SECURITY_KEY))
        .respond_with(response)
        .expect(1)
        .mount(server)
        .await;
}

fn receipt() -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({"id": MESSAGE_ID, "message": "Queued"}))
}

fn rejected_envelope() -> Delivery {
    Delivery::Failed {
        reason: "unrenderable".into(),
        status: None,
    }
}

async fn requests(server: &MockServer) -> Result<Vec<Request>> {
    server
        .received_requests()
        .await
        .context("inspect the received Mailgun requests")
}

fn security_config(server: &MockServer) -> Result<NotifierConfig> {
    Ok(NotifierConfig {
        adapter: NotifierAdapter::Mailgun,
        security_from: Some("security@alerts.example.test".into()),
        security_key: Some(SECURITY_KEY.to_owned().into()),
        mailgun_api_url: Some(server.uri().parse()?),
        ..NotifierConfig::default()
    })
}
