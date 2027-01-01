use anyhow::{Context, Result};
use lorebay_messages::Locale;
use lorebay_notifications::{
    Action, EmailClass, HostFooter, HostMail, Link, RenderedText, render_host_mail,
};
use url::Url;

use super::helpers::{CapturingNotifier, WEB_BASE, verbatim};

#[test]
fn render_host_mail_draws_second_link_as_text_link_under_action() -> Result<()> {
    let web_base = Url::parse(WEB_BASE)?;
    let notifier = CapturingNotifier::default();
    let second_url = format!("{WEB_BASE}/reset-password");
    let mail = HostMail::builder()
        .class(EmailClass::Security)
        .to("alice@example.com")
        .footer(HostFooter::Security)
        .text(
            RenderedText::builder()
                .subject(verbatim("You already have an account"))
                .lines(vec![verbatim(
                    "Someone tried to create an account with this email address.",
                )])
                .action(
                    Action::builder()
                        .sentence(verbatim("Sign in to your account instead."))
                        .link(
                            Link::builder()
                                .label(verbatim("Sign in"))
                                .url(Url::parse(&format!("{WEB_BASE}/sign-in"))?)
                                .build(),
                        )
                        .build(),
                )
                .build(),
        )
        .second_link(Some(
            Link::builder()
                .label(verbatim("Set a new password"))
                .url(Url::parse(&second_url)?)
                .build(),
        ))
        .build();
    let rendered = render_host_mail(&mail, &notifier, &web_base, &Locale::ENGLISH)?;
    assert_eq!(rendered.html.matches(r##"bgcolor="#1f6f78""##).count(), 1);
    let button = rendered
        .html
        .find(r##"bgcolor="#1f6f78""##)
        .context("missing action button")?;
    let anchor = rendered
        .html
        .find(&format!(r#"href="{second_url}""#))
        .context("missing second link anchor")?;
    assert!(anchor > button);
    let label = rendered.html[anchor..]
        .find("Set a new password")
        .context("missing second link label")?;
    assert!(label > 0);
    assert!(
        rendered
            .text
            .contains(&format!("Set a new password\n{second_url}\n"))
    );
    Ok(())
}
