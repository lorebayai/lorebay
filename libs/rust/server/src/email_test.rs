use anyhow::{Result, anyhow};
use lorebay_messages::{AccountLanguage, Catalogs, message};
use lorebay_notifications::{
    EmailClass, EmailSettings, HostFooter, HostMail, Notifier, NotifierAdapter, RenderedText,
    SmtpNotifier, SmtpRefusal, render_host_mail,
};

use crate::bases::resolve;
use crate::{ServerConfig, messages};

pub(crate) async fn run(
    config: &ServerConfig,
    emails: &EmailSettings,
    catalogs: &Catalogs,
    to: &str,
) -> Result<String> {
    if config.notifier.adapter != NotifierAdapter::Smtp {
        return Err(anyhow!("Email test needs notifier.adapter set to smtp."));
    }
    let notifier = SmtpNotifier::new(&config.notifier, emails)
        .map_err(|_| anyhow!("Can't prepare the mail connection. Check notifier.smtp_server."))?;
    if !notifier.capabilities().offers_email(EmailClass::Security) {
        return Err(anyhow!(
            "Email test can't run: check {}.",
            notifier.invalid_keys().join(", ")
        ));
    }
    let mail = HostMail::builder()
        .class(EmailClass::Security)
        .to(to)
        .text(
            RenderedText::builder()
                .subject(message!(messages, "server-email-test-subject"))
                .lines(vec![message!(messages, "server-email-test-body")])
                .build(),
        )
        .footer(HostFooter::Reason(message!(
            messages,
            "server-email-test-reason"
        )))
        .build();
    let bases = resolve(&config.bases)?;
    let rendered = render_host_mail(
        &mail,
        &notifier,
        &bases.web,
        &catalogs.pick(&AccountLanguage::default()),
    )
    .map_err(|_| refusal(SmtpRefusal::Unrenderable, config))?;
    notifier
        .send(&rendered)
        .await
        .map_err(|error| refusal(error, config))?;
    Ok(format!("Email works. A test message went to {to}."))
}

fn refusal(error: SmtpRefusal, config: &ServerConfig) -> anyhow::Error {
    match error {
        SmtpRefusal::Credentials { .. } => {
            anyhow!("The mail provider refused the user name or password.")
        }
        SmtpRefusal::Sender { .. } => anyhow!(
            "The mail provider doesn't let this account send from {}.",
            config.notifier.security_from.as_deref().unwrap_or_default()
        ),
        SmtpRefusal::Unreachable => anyhow!(
            "Can't reach the mail server {}. Check its name, port and the network.",
            config.notifier.smtp_server.as_deref().unwrap_or_default()
        ),
        SmtpRefusal::Temporary { code } => anyhow!(
            "The mail provider refused the test message for now (SMTP {code}). Try again later."
        ),
        SmtpRefusal::Rejected { code } => {
            anyhow!("The mail provider refused the test message (SMTP {code}).")
        }
        SmtpRefusal::Unrenderable => {
            anyhow!("Can't build the test message. Check the sender and the --to address.")
        }
    }
}
