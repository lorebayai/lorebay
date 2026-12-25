use std::time::Duration;

use axum::Router;
use axum::extract::rejection::PathRejection;
use axum::extract::{Extension, Path, State};
use axum::http::header::HeaderName;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use lorebay_core::{PreviewTab, PreviewTabRendition, read_preview_tab};
use lorebay_http::{ApiTime, RequestLanguage};
use lorebay_messages::{Locale, Message, message};

use crate::live_mode::{list_header, single_header};
use crate::messages;
use crate::preview_grants::grant_refused_message;
use crate::preview_route::{hidden, not_found, refused};
use crate::problems::ApiProblem;
use crate::{GrantPurpose, LiveSettings, WebApiState, live_scripts_on};

/// The tab page and its key-authenticated renewal route, with no other sign-in.
/// The page renews its grant every `renewed_every`, which must be shorter than a grant lasts.
pub fn preview_tab_routes<S: WebApiState>(
    settings: LiveSettings,
    renewed_every: Duration,
) -> Router<S> {
    Router::new()
        .route("/previews/{token}/tab", get(tab::<S>))
        .route("/previews/{token}/tab/renewals", post(renew_tab::<S>))
        .layer(Extension(TabSettings {
            live: settings,
            renewed_every,
        }))
}

#[derive(Clone)]
struct TabSettings {
    live: LiveSettings,
    renewed_every: Duration,
}

async fn tab<S: WebApiState>(
    State(state): State<S>,
    Extension(TabSettings {
        live,
        renewed_every,
    }): Extension<TabSettings>,
    language: Option<Extension<RequestLanguage>>,
    asked: HeaderMap,
    path: Result<Path<String>, PathRejection>,
) -> Result<Response, Response> {
    let Path(token) = path.map_err(|_| refused())?;
    let opened = state
        .open_tab_grant(&token)
        .await
        .map_err(|error| ApiProblem::from(error).into_response())?
        .ok_or_else(refused)?;
    if opened.grant.purpose != GrantPurpose::Tab {
        return Err(not_found());
    }
    let preview = read_preview_tab(
        state.library(),
        &opened.grant.caller,
        opened.grant.version_id,
    )
    .await
    .map_err(hidden)?
    .ok_or_else(not_found)?;
    let Some(base) = live.preview_base.as_deref() else {
        return Err(refused());
    };
    let ua = list_header(&asked, "sec-ch-ua");
    let ua_platform = single_header(&asked, "sec-ch-ua-platform");
    let scripts = live_scripts_on(true, ua.as_deref(), ua_platform);
    let (state_attr, note) = if opened.lapsed {
        ("lapsed", None)
    } else {
        tab_state(scripts, preview)
    };
    tab_response(
        base,
        &token,
        &live.tab_script_hash,
        (state_attr, note, renewed_every),
        language,
    )
}

fn tab_state(scripts: bool, preview: PreviewTab) -> (&'static str, Option<Message>) {
    if scripts {
        ("live", None)
    } else {
        match preview.scripts_off {
            PreviewTabRendition::Ready if preview.is_page => {
                ("live", Some(message!(messages, "previews-tab-scripts-off")))
            }
            PreviewTabRendition::Ready => ("live", None),
            PreviewTabRendition::Preparing => (
                "preparing",
                Some(message!(messages, "previews-tab-preparing")),
            ),
            PreviewTabRendition::Failed => {
                ("failed", Some(message!(messages, "previews-tab-failed")))
            }
        }
    }
}

fn tab_response(
    base: &str,
    token: &str,
    script_hash: &str,
    (state_attr, note, renewed_every): (&str, Option<Message>, Duration),
    language: Option<Extension<RequestLanguage>>,
) -> Result<Response, Response> {
    let locale = language.map_or(Locale::ENGLISH, |Extension(language)| language.locale());
    let word = |message: Message| message.render_html(&locale).unwrap_or_default();
    let note_text = note.map(word).unwrap_or_default();
    let ended = word(grant_refused_message());
    // A page with no icon makes the browser ask for `/favicon.ico`, which the policy would report.
    let csp = format!(
        "default-src 'none'; script-src 'sha256-{script_hash}'; frame-src {base}previews/{token}/live; \
         connect-src {base}previews/{token}/tab/renewals; img-src data:; frame-ancestors 'none'"
    );
    let csp = HeaderValue::from_str(&csp)
        .map_err(|error| ApiProblem::internal(&error).into_response())?;
    let renew_ms = renewed_every.as_millis();
    let html = format!(
        "<!doctype html><meta charset=\"utf-8\"><title>Lorebay Preview</title>\
         <link rel=\"icon\" href=\"data:,\">\
         <body data-state=\"{state_attr}\" data-renew-ms=\"{renew_ms}\" data-ended=\"{ended}\">\
         <p id=\"n\">{note_text}</p>\
         <script>{TAB_SCRIPT}</script></body>"
    );
    let headers = [
        (
            header::CONTENT_TYPE,
            HeaderValue::from_static("text/html; charset=utf-8"),
        ),
        (header::CONTENT_LENGTH, HeaderValue::from(html.len())),
        (header::CONTENT_SECURITY_POLICY, csp),
        (
            HeaderName::from_static("cross-origin-opener-policy"),
            HeaderValue::from_static("same-origin"),
        ),
        (
            header::VARY,
            HeaderValue::from_static("Sec-CH-UA, Sec-CH-UA-Platform"),
        ),
    ];
    let mut response = (headers, html).into_response();
    if let Some(Extension(language)) = language {
        language.apply(response.headers_mut());
    }
    Ok(response)
}

async fn renew_tab<S: WebApiState>(
    State(state): State<S>,
    asked: HeaderMap,
    path: Result<Path<String>, PathRejection>,
) -> Result<Response, Response> {
    let Path(token) = path.map_err(|_| refused())?;
    let key = single_header(&asked, "lorebay-tab-key")
        .filter(|value| !value.is_empty())
        .ok_or_else(refused)?;
    let expires_at = state
        .renew_tab_grant(&token, key)
        .await
        .map_err(hidden)?
        .ok_or_else(refused)?;
    let header = HeaderValue::from_str(&ApiTime(expires_at).wire_value())
        .map_err(|error| ApiProblem::internal(&error).into_response())?;
    Ok((
        StatusCode::NO_CONTENT,
        [(HeaderName::from_static("lorebay-expires-at"), header)],
    )
        .into_response())
}

pub(crate) const TAB_SCRIPT: &str = r#"(() => {
  const body = document.body;
  const note = document.getElementById("n");
  const state = body.dataset.state || "";
  const storageKey = "lorebay:tab-key:" + location.pathname;
  const hash = location.hash;
  let key = hash.length > 1 ? hash.slice(1) : "";
  if (hash) {
    history.replaceState(null, "", location.pathname);
    if (key) {
      try { sessionStorage.setItem(storageKey, key); } catch {}
    }
  } else {
    try { key = sessionStorage.getItem(storageKey) || ""; } catch { key = ""; }
  }
  document.documentElement.style.height = "100%";
  body.style.margin = "0";
  body.style.height = "100%";
  body.style.display = "flex";
  body.style.flexDirection = "column";
  note.style.margin = "0";
  note.style.fontFamily = "system-ui, sans-serif";
  note.style.fontSize = "14px";
  if (note.textContent) {
    note.style.padding = "8px 12px";
  } else {
    note.style.display = "none";
  }
  let frame = null;
  if (state === "live") {
    frame = document.createElement("iframe");
    frame.setAttribute("sandbox", "allow-scripts");
    frame.style.border = "0";
    frame.style.width = "100%";
    frame.style.flex = "1";
    frame.style.minHeight = "0";
    frame.style.display = "block";
    let loaded = false;
    frame.addEventListener("load", () => {
      if (!loaded) {
        loaded = true;
        return;
      }
      if (frame) {
        frame.remove();
        frame = null;
      }
    });
    frame.src = "live";
    body.insertBefore(frame, note);
  }
  const showEnded = () => {
    key = "";
    try { sessionStorage.removeItem(storageKey); } catch {}
    if (frame) {
      frame.remove();
      frame = null;
    }
    note.textContent = body.dataset.ended;
    note.style.padding = "16px";
    note.style.display = "block";
  };
  if (!key) {
    if (state === "lapsed") showEnded();
    return;
  }
  let timer = 0;
  let renewing = false;
  const renew = async () => {
    if (renewing || !key) return;
    renewing = true;
    try {
      const response = await fetch("tab/renewals", {
        method: "POST",
        headers: { "Lorebay-Tab-Key": key },
        credentials: "omit",
      });
      if (response.status === 204) {
        if (state === "preparing" || state === "lapsed") {
          location.reload();
        }
      } else if (response.status === 403) {
        clearInterval(timer);
        showEnded();
      }
    } catch {} finally {
      renewing = false;
    }
  };
  timer = setInterval(renew, Number(body.dataset.renewMs));
  document.addEventListener("visibilitychange", () => {
    if (document.visibilityState === "visible") void renew();
  });
  if (state === "lapsed") void renew();
})();"#;
