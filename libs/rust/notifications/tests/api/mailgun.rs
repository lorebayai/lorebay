use std::str;

use anyhow::{Context, Result};
use lorebay_notifications::{
    Channel, Delivery, EmailClass, EmailSettings, InlineImage, MailgunNotifier, Notifier,
    NotifierAdapter, NotifierConfig, RenderedEmail,
};
use serde_json::json;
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
