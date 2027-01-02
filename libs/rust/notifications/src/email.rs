use std::iter;

use askama::{Error, Template};
use lorebay_messages::{Locale, Message, Value as MessageValue, message};
use url::{Host, Url};

use crate::card::{Button, Card, Checks, Heading};
use crate::types::format_email_quote;
use crate::{
    Category, EmailClass, EmailRule, InlineImage, Link, NotificationClass, Notifier, RenderedEmail,
    RenderedText, messages,
};

/// The logo every email opens with: the light lockup at twice its shown size.
pub(crate) const LOGO: InlineImage = InlineImage {
    name: "lorebay-logo.png",
    png: include_bytes!("../templates/email/lorebay-logo.png"),
};

/// Fields needed to render the daily waiting subject with its excerpt clipped to `preheader_chars`.
pub(crate) struct WaitingSubject {
    pub(crate) personal: bool,
    pub(crate) org: MessageValue,
    pub(crate) waiting: MessageValue,
    pub(crate) first: Message,
}

/// What a digest shows in place of a notice's subject and lines.
pub(crate) struct DigestBody {
    pub(crate) kicker: Message,
    pub(crate) meta: Message,
    pub(crate) heading: Heading,
    pub(crate) button: Option<Button>,
    pub(crate) primary: Vec<DigestRow>,
    pub(crate) more_link: Option<Link>,
    pub(crate) counts: Vec<Link>,
    pub(crate) note: Option<Message>,
    pub(crate) sections: Vec<DigestSection>,
    /// When the digest comes and why, for the footer.
    pub(crate) schedule: Message,
    /// `emails.advanced.quote.line`, applied after wording the preheader or subject excerpt in the reader's language.
    pub(crate) preheader_chars: usize,
    pub(crate) waiting_subject: Option<WaitingSubject>,
}

impl DigestBody {
    /// Drops every link `keep` refuses, and buttons or count links that only open one.
    pub(crate) fn retain_links(&mut self, keep: impl Fn(&Url) -> bool) {
        self.button.take_if(|button| !keep(&button.url));
        for row in &mut self.primary {
            row.url.take_if(|url| !keep(url));
        }
        self.more_link.take_if(|link| !keep(&link.url));
        self.counts.retain(|link| keep(&link.url));
        for section in &mut self.sections {
            for row in &mut section.rows {
                row.url.take_if(|url| !keep(url));
            }
            section.links.retain(|link| keep(&link.url));
            section.more_link.take_if(|link| !keep(&link.url));
        }
    }
}

pub(crate) struct DigestSection {
    pub(crate) heading: Option<Message>,
    pub(crate) rows: Vec<DigestRow>,
    /// Unbroken count links rendered below any rows (used for weekly news below Waiting on you).
    pub(crate) links: Vec<Link>,
    /// Renders rows with hairline dividers and primary waiting typography.
    pub(crate) ruled: bool,
    pub(crate) more_link: Option<Link>,
}

pub(crate) struct DigestRow {
    pub(crate) title: Message,
    /// Muted line beneath the title (asker, maker, or one-line goal note).
    pub(crate) subtitle: Option<Message>,
    /// Leading state label on a goal row (e.g. `Off track.`, `On track.`).
    pub(crate) status_lead: Option<Message>,
    /// Whether `status_lead` renders bold in danger red (`Off track.`).
    pub(crate) status_danger: bool,
    /// Goal check count and bar, rendered between the title and the subtitle.
    pub(crate) checks: Option<Checks>,
    /// Renders the row with goal-heading typography even when it has no checks.
    pub(crate) is_goal: bool,
    pub(crate) details: Vec<Message>,
    pub(crate) url: Option<Url>,
}

impl DigestRow {
    pub(crate) fn plain(title: impl Into<Message>) -> Self {
        Self {
            title: title.into(),
            subtitle: None,
            status_lead: None,
            status_danger: false,
            checks: None,
            is_goal: false,
            details: Vec::new(),
            url: None,
        }
    }
}

#[derive(Default)]
pub(crate) struct EmailContext<'a> {
    pub(crate) title: Option<&'a Message>,
    pub(crate) body_paragraphs: bool,
    /// The footer's page for turning off the category the email belongs to.
    pub(crate) unsubscribe_page: Option<Url>,
    pub(crate) settings: Option<Url>,
    /// Where the logo leads.
    pub(crate) home: Option<Url>,
    /// Takes the place of the notice's title, lines and action.
    pub(crate) card: Option<&'a Card>,
    pub(crate) digest: Option<&'a DigestBody>,
    pub(crate) second_link: Option<&'a Link>,
}

/// What an email is sent under.
pub(crate) struct Envelope<'a> {
    pub(crate) class: EmailClass,
    pub(crate) from: &'a str,
    pub(crate) to: String,
    pub(crate) subject: &'a Message,
    /// The one-click address of a category's email.
    pub(crate) unsubscribe: Option<Url>,
    /// Optional `Reply-To` header value.
    pub(crate) reply_to: Option<String>,
}

pub(crate) enum EmailFooter<'a> {
    Notification {
        class: NotificationClass,
        rule: &'a EmailRule,
        reason: Option<Message>,
    },
    Safety,
}

/// Explains why the reader gets the email and any always-sent policy.
pub(crate) fn footer(
    class: &NotificationClass,
    email: &EmailRule,
    reason: Option<Message>,
) -> Vec<Message> {
    match (class, email, reason) {
        (
            NotificationClass::Security | NotificationClass::Transactional,
            EmailRule::Always { footer, .. },
            _,
        ) => vec![
            footer.clone(),
            message!(messages, "notifications-why-account"),
        ],
        (
            NotificationClass::Activity { category: None },
            EmailRule::Always { .. },
            Some(reason),
        ) => vec![reason],
        (
            NotificationClass::Activity { category: None },
            EmailRule::Always { footer, .. },
            None,
        ) => vec![
            footer.clone(),
            message!(messages, "notifications-why-address"),
        ],
        (
            NotificationClass::Activity {
                category: Some(Category::Digest),
            },
            _,
            _,
        ) => Vec::new(),
        (
            NotificationClass::Activity {
                category: Some(Category::WaitingOnYou),
            },
            _,
            _,
        ) => vec![message!(messages, "notifications-why-waiting")],
        _ => Vec::new(),
    }
}

/// The footer's lines: when a digest comes, then why the reader gets the email.
pub(crate) fn footer_lines(kind: EmailFooter<'_>, digest: Option<&DigestBody>) -> Vec<Message> {
    let mut lines = match kind {
        EmailFooter::Notification {
            class,
            rule,
            reason,
        } => footer(&class, rule, reason),
        EmailFooter::Safety => vec![message!(messages, "notifications-always-safety")],
    };
    lines.splice(0..0, digest.map(|digest| digest.schedule.clone()));
    lines
}

/// The From value of email of `class`, where the notifier sends it.
pub(crate) fn sender(notifier: &dyn Notifier, class: EmailClass) -> Option<&str> {
    notifier
        .capabilities()
        .offers_email(class)
        .then(|| notifier.from(class))
        .flatten()
        .filter(|from| !from.is_empty())
}

/// Words the email in `locale`, in the one layout every email has.
pub(crate) fn render_email(
    envelope: Envelope<'_>,
    rendered: &RenderedText,
    footer: &[Message],
    context: &EmailContext<'_>,
    locale: &Locale,
) -> Result<RenderedEmail, Error> {
    let clipped_subject = subject_message(envelope.subject, context.digest, locale)?;
    let title = if context.card.is_some() || context.digest.is_some() {
        &clipped_subject
    } else {
        context.title.unwrap_or(&rendered.subject)
    };
    let data = Layout {
        locale: *locale,
        body_paragraphs: context.body_paragraphs,
        preheader: preheader(rendered, context, locale)?,
        rendered,
        card: context.card,
        digest: context.digest,
        title,
        logo: LOGO.name,
        home: context.home.as_ref(),
        footer,
        second_link: context.second_link,
        unsubscribe: context
            .unsubscribe_page
            .as_ref()
            .map(|url| UnsubscribeLink {
                words: message!(messages, "notifications-unsubscribe"),
                url,
            }),
        settings: context.settings.as_ref(),
        manage: message!(messages, "notifications-manage"),
    };
    let (text, html) = data.render()?;
    Ok(RenderedEmail {
        class: envelope.class,
        from: envelope.from.to_owned(),
        to: envelope.to,
        subject: clipped_subject
            .render_notice(locale)
            .ok_or(Error::ValueMissing)?,
        text,
        html,
        unsubscribe: envelope.unsubscribe,
        reply_to: envelope.reply_to,
        inline_images: iter::once(LOGO)
            .chain(context.card.and_then(Card::tool_mark))
            .collect(),
    })
}

/// Drops the action's link unless it stays on the server's web base.
pub(crate) fn retain_local_action(text: &mut RenderedText, base: &Url) {
    let Some(action) = &mut text.action else {
        return;
    };
    if action
        .link
        .as_ref()
        .is_some_and(|link| !is_local_target(&link.url, base))
    {
        action.link = None;
    }
}

pub(crate) fn is_local_target(url: &Url, base: &Url) -> bool {
    let prefix = base.path().trim_end_matches('/');
    url.origin() == base.origin()
        && url.username().is_empty()
        && url.password().is_none()
        && (url.path() == prefix
            || url
                .path()
                .strip_prefix(prefix)
                .is_some_and(|path| path.starts_with('/')))
}

/// Clips an unclipped daily waiting subject excerpt to `emails.advanced.quote.line`.
fn subject_message(
    fallback: &Message,
    digest: Option<&DigestBody>,
    locale: &Locale,
) -> Result<Message, Error> {
    let Some(digest) = digest else {
        return Ok(fallback.clone());
    };
    let Some(waiting) = digest.waiting_subject.as_ref() else {
        return Ok(fallback.clone());
    };
    let raw = waiting
        .first
        .render_notice(locale)
        .ok_or(Error::ValueMissing)?;
    let first = MessageValue::Text(format_email_quote(&raw, digest.preheader_chars));
    Ok(if waiting.personal {
        message!(
            messages,
            "notifications-digest-waiting-first-personal",
            waiting = waiting.waiting.clone(),
            first = first,
        )
    } else {
        message!(
            messages,
            "notifications-digest-waiting-first",
            org = waiting.org.clone(),
            waiting = waiting.waiting.clone(),
            first = first,
        )
    })
}

/// A digest's preview quotes its first news, so it is cut once worded.
fn preheader(
    rendered: &RenderedText,
    context: &EmailContext<'_>,
    locale: &Locale,
) -> Result<Option<String>, Error> {
    let Some(preheader) = &rendered.preheader else {
        return Ok(None);
    };
    let words = preheader.render_notice(locale).ok_or(Error::ValueMissing)?;
    Ok(Some(match context.digest {
        Some(digest) => format_email_quote(&words, digest.preheader_chars),
        None => words,
    }))
}

pub(crate) fn action_url(base: &Url, path: &str) -> Option<Url> {
    if !valid_email_url_base(base) {
        return None;
    }
    let mut url = base.clone();
    url.path_segments_mut()
        .ok()?
        .pop_if_empty()
        .extend(path.trim_start_matches('/').split('/'));
    Some(url)
}

pub(crate) fn valid_email_url_base(base: &Url) -> bool {
    (base.scheme() == "https"
        || base.scheme() == "http" && base.host().as_ref().is_some_and(loopback_host))
        && base.has_host()
        && base.username().is_empty()
        && base.password().is_none()
        && base.query().is_none()
        && base.fragment().is_none()
}

pub(crate) fn invalid_setting_char(character: char) -> bool {
    character.is_whitespace() || character.is_control()
}

pub(crate) fn sending_domain(address: &str) -> Option<&str> {
    let (local, domain) = address.split_once('@')?;
    let valid_local = !local.is_empty()
        && !local
            .chars()
            .any(|character| invalid_setting_char(character) || matches!(character, '<' | '>'));
    let valid_domain = domain.split('.').all(|label| {
        !label.is_empty()
            && label
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    });
    (valid_local && valid_domain).then_some(domain)
}

pub(crate) fn loopback_host(host: &Host<&str>) -> bool {
    match host {
        Host::Domain("localhost") => true,
        Host::Ipv4(address) => address.is_loopback(),
        Host::Ipv6(address) => address.is_loopback(),
        _ => false,
    }
}

#[derive(Template)]
#[template(path = "email/layout.html")]
struct HtmlLayout<'a> {
    data: &'a Layout<'a>,
}

struct Layout<'a> {
    locale: Locale,
    body_paragraphs: bool,
    preheader: Option<String>,
    rendered: &'a RenderedText,
    card: Option<&'a Card>,
    digest: Option<&'a DigestBody>,
    title: &'a Message,
    logo: &'static str,
    home: Option<&'a Url>,
    footer: &'a [Message],
    second_link: Option<&'a Link>,
    unsubscribe: Option<UnsubscribeLink<'a>>,
    settings: Option<&'a Url>,
    manage: Message,
}

impl Layout<'_> {
    fn direction(&self) -> &'static str {
        if self.locale.is_right_to_left() {
            "rtl"
        } else {
            "ltr"
        }
    }

    /// The side text starts on, for the properties clients know no logical form of.
    fn start(&self) -> &'static str {
        if self.locale.is_right_to_left() {
            "right"
        } else {
            "left"
        }
    }

    fn end(&self) -> &'static str {
        if self.locale.is_right_to_left() {
            "left"
        } else {
            "right"
        }
    }

    fn render(&self) -> Result<(String, String), Error> {
        Ok((
            TextLayout { data: self }.render()?,
            HtmlLayout { data: self }.render()?,
        ))
    }
}

#[derive(Template)]
#[template(path = "email/layout.txt")]
struct TextLayout<'a> {
    data: &'a Layout<'a>,
}

struct UnsubscribeLink<'a> {
    words: Message,
    url: &'a Url,
}

mod filters {
    use std::fmt::Display;

    use askama::filters::Safe;
    use askama::{Error, Result, Values};
    use lorebay_messages::{Locale, Message, Value};

    #[askama::filter_fn]
    pub fn break_lines(
        html: impl Display,
        _: &dyn Values,
        preserve: &bool,
    ) -> Result<Safe<String>> {
        let html = html.to_string();
        Ok(Safe(if *preserve {
            html.replace('\n', "<br>")
        } else {
            html
        }))
    }

    /// The words for a part askama escapes itself, or for the plain-text part.
    #[askama::filter_fn]
    pub fn plain(message: &Message, _: &dyn Values, locale: &Locale) -> Result<String> {
        message.render_notice(locale).ok_or(Error::ValueMissing)
    }

    /// The words as escaped HTML, each value of unknown direction isolated.
    #[askama::filter_fn]
    pub fn marked(message: &Message, _: &dyn Values, locale: &Locale) -> Result<Safe<String>> {
        message
            .render_html(locale)
            .map(Safe)
            .ok_or(Error::ValueMissing)
    }

    #[askama::filter_fn]
    pub fn number(value: &Value, _: &dyn Values, locale: &Locale) -> Result<String> {
        value.render(locale).ok_or(Error::ValueMissing)
    }

    /// Keeps each key such as T-41 in the HTML's text on one line.
    #[askama::filter_fn]
    pub fn whole_keys(html: impl Display, _: &dyn Values) -> Result<Safe<String>> {
        Ok(Safe(over_text(&html.to_string(), keep_keys)))
    }

    /// Sets a large line's numbers in Times, since Georgia's digits drop below the line.
    #[askama::filter_fn]
    pub fn figures(html: impl Display, _: &dyn Values) -> Result<Safe<String>> {
        Ok(Safe(over_text(&html.to_string(), set_figures)))
    }

    /// Rewrites the HTML's text, leaving its tags.
    fn over_text(html: &str, rewrite: fn(&str, &mut String)) -> String {
        let mut marked = String::with_capacity(html.len());
        let mut rest = html;
        while !rest.is_empty() {
            let (text, tags) = rest.split_at(rest.find('<').unwrap_or(rest.len()));
            rewrite(text, &mut marked);
            let (tag, after) = tags.split_at(tags.find('>').map_or(tags.len(), |end| end + 1));
            marked.push_str(tag);
            rest = after;
        }
        marked
    }

    /// Wraps each number that is no part of a word or a character reference.
    fn set_figures(text: &str, marked: &mut String) {
        let mut rest = text;
        while let Some(at) = rest.find(|one: char| one.is_ascii_digit()) {
            let (before, from) = rest.split_at(at);
            let end = from
                .find(|one: char| !(one.is_ascii_digit() || ",.:".contains(one)))
                .unwrap_or(from.len());
            let (run, after) = from.split_at(end);
            let number = run.trim_end_matches([',', '.', ':']);
            let joined = before
                .chars()
                .next_back()
                .is_some_and(|one| one.is_alphanumeric() || one == '_')
                || before.ends_with("&#");
            marked.push_str(before);
            if joined {
                marked.push_str(number);
            } else {
                marked.push_str("<span style=\"font-family: 'Times New Roman', Times, serif\">");
                marked.push_str(number);
                marked.push_str("</span>");
            }
            marked.push_str(&run[number.len()..]);
            rest = after;
        }
        marked.push_str(rest);
    }

    /// Wraps each key that no ASCII letter, digit or hyphen touches, in any language's text.
    fn keep_keys(text: &str, marked: &mut String) {
        let bytes = text.as_bytes();
        let joins = |at: usize| {
            bytes
                .get(at)
                .is_some_and(|&one| one.is_ascii_alphanumeric() || one == b'-')
        };
        let digit = |at: usize| bytes.get(at).is_some_and(u8::is_ascii_digit);
        let mut copied = 0;
        for (start, &kind) in bytes.iter().enumerate() {
            let opens = kind.is_ascii_uppercase()
                && bytes.get(start + 1) == Some(&b'-')
                && digit(start + 2)
                && !(start > 0 && joins(start - 1));
            if !opens {
                continue;
            }
            let mut end = start + 2;
            while digit(end) {
                end += 1;
            }
            if !joins(end) {
                marked.push_str(&text[copied..start]);
                marked.push_str("<span style=\"white-space: nowrap\">");
                marked.push_str(&text[start..end]);
                marked.push_str("</span>");
                copied = end;
            }
        }
        marked.push_str(&text[copied..]);
    }
}
