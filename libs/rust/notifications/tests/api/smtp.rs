use std::future::pending;
use std::net::TcpListener;
use std::time::Duration;

use anyhow::{Context, Result};
use lorebay_notifications::{
    Channel, Delivery, EmailClass, EmailSettings, InlineImage, Notifier, NotifierAdapter,
    NotifierConfig, RenderedEmail, SmtpNotifier, SmtpRefusal,
};
use lorebay_testkit::mailpit::{Mailpit, PASSWORD, USERNAME, mailpit};
use tokio::net::TcpListener as AsyncTcpListener;
use tokio::time::timeout;
use uuid::Uuid;

#[tokio::test]
async fn smtp_delivers_from_class_identity() -> Result<()> {
    let mailpit = mailpit().await?;
    let notifier = SmtpNotifier::new(&config(&mailpit, PASSWORD), &EmailSettings::default())?;
    assert_eq!(notifier.capabilities().channels, [Channel::Email]);
    for (class, address) in [
        (EmailClass::Activity, "updates@updates.example.test"),
        (EmailClass::Security, "security@alerts.example.test"),
        (EmailClass::Transactional, "receipts@receipts.example.test"),
    ] {
        assert!(notifier.capabilities().offers_email(class));
        let email = email(&notifier, class)?;
        let Delivery::Sent { message: Some(id) } = notifier.deliver(&email).await else {
            anyhow::bail!("SMTP did not accept the email");
        };
        let received = mailpit.message(&email.to).await?;
        assert_eq!(received["From"]["Name"], "Lorebay");
        assert_eq!(received["From"]["Address"], address);
        assert_eq!(
            received["Text"].as_str().context("plain text")?.trim(),
            email.text
        );
        assert!(
            received["HTML"]
                .as_str()
                .context("HTML")?
                .contains("cid:logo.png")
        );
        assert_eq!(received["Inline"][0]["ContentID"], "logo.png");
        let headers = mailpit
            .headers(received["ID"].as_str().context("message ID")?)
            .await?;
        assert_eq!(headers["From"][0], email.from);
        assert_eq!(headers["Message-Id"][0], id);
        assert!(id.ends_with(&format!(
            "@{}>",
            address.split_once('@').context("sender domain")?.1
        )));
        assert_eq!(
            headers["List-Unsubscribe"][0],
            "<https://app.example.test/unsubscribe>"
        );
        assert_eq!(
            headers["List-Unsubscribe-Post"][0],
            "List-Unsubscribe=One-Click"
        );
        assert_eq!(headers["Reply-To"][0], "help@example.test");
    }
    Ok(())
}

#[tokio::test]
async fn smtp_retries_refused_credentials() -> Result<()> {
    let mailpit = mailpit().await?;
    let notifier = SmtpNotifier::new(
        &config(&mailpit, "wrong password"),
        &EmailSettings::default(),
    )?;
    let email = email(&notifier, EmailClass::Security)?;
    assert_eq!(
        notifier.send(&email).await,
        Err(SmtpRefusal::Credentials { code: 535 })
    );
    assert_eq!(
        notifier.deliver(&email).await,
        Delivery::Retry {
            wait: None,
            status: Some(535)
        }
    );
    Ok(())
}

#[tokio::test]
async fn smtp_retries_unreachable_server() -> Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let server = listener.local_addr()?.to_string();
    drop(listener);
    let cfg = NotifierConfig::builder()
        .adapter(NotifierAdapter::Smtp)
        .smtp_server(Some(server))
        .security_from(Some("security@example.test".into()))
        .build();
    let notifier = SmtpNotifier::new(&cfg, &EmailSettings::default())?;
    let email = email(&notifier, EmailClass::Security)?;
    assert_eq!(notifier.send(&email).await, Err(SmtpRefusal::Unreachable));
    assert_eq!(
        notifier.deliver(&email).await,
        Delivery::Retry {
            wait: None,
            status: None
        }
    );
    Ok(())
}

#[tokio::test]
async fn smtp_retries_when_server_holds_banner() -> Result<()> {
    let listener = AsyncTcpListener::bind("127.0.0.1:0").await?;
    let cfg = NotifierConfig::builder()
        .adapter(NotifierAdapter::Smtp)
        .smtp_server(Some(listener.local_addr()?.to_string()))
        .security_from(Some("security@example.test".into()))
        .build();
    let held = tokio::spawn(async move {
        let first = listener.accept().await.unwrap();
        let second = listener.accept().await.unwrap();
        pending::<()>().await;
        drop((first, second));
    });
    let settings = EmailSettings::builder()
        .provider_timeout(Duration::from_millis(50))
        .build();
    let notifier = SmtpNotifier::new(&cfg, &settings)?;
    let email = email(&notifier, EmailClass::Security)?;
    assert_eq!(
        timeout(Duration::from_secs(60), notifier.send(&email))
            .await
            .context("SMTP send did not time out while the banner was held")?,
        Err(SmtpRefusal::Unreachable)
    );
    assert_eq!(
        timeout(Duration::from_secs(60), notifier.deliver(&email))
            .await
            .context("SMTP delivery did not time out while the banner was held")?,
        Delivery::Retry {
            wait: None,
            status: None
        }
    );
    held.abort();
    Ok(())
}

fn config(mailpit: &Mailpit, password: &str) -> NotifierConfig {
    NotifierConfig::builder()
        .adapter(NotifierAdapter::Smtp)
        .smtp_server(Some(mailpit.smtp_server().into()))
        .smtp_username(Some(USERNAME.to_owned().into()))
        .smtp_password(Some(password.to_owned().into()))
        .activity_from(Some("updates@updates.example.test".into()))
        .security_from(Some("security@alerts.example.test".into()))
        .transactional_from(Some("receipts@receipts.example.test".into()))
        .build()
}

fn email(notifier: &dyn Notifier, class: EmailClass) -> Result<RenderedEmail> {
    Ok(RenderedEmail::builder()
        .class(class)
        .from(notifier.from(class).context("class sender")?)
        .to(format!("member-{}@example.test", Uuid::now_v7()))
        .subject("Your update")
        .text("Read your update.")
        .html("<p>Read your update.</p><img src=\"cid:logo.png\">")
        .inline_images(vec![
            InlineImage::builder()
                .name("logo.png")
                .png(b"png".as_slice())
                .build(),
        ])
        .unsubscribe(Some("https://app.example.test/unsubscribe".parse()?))
        .reply_to(Some("help@example.test".into()))
        .build())
}
