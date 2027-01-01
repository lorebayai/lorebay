use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use lorebay_messages::Message;
use lorebay_types::Clock;
use reqwest::{Response, StatusCode};
use serde_json::{Value, json};

use crate::fixture_password_hash;

pub const PKCE_CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
pub const PKCE_VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
pub const TEST_HASH_KEY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

/// Controllable [`Clock`] for deterministic time-based tests.
#[derive(Clone, Debug)]
pub struct TestClock(Arc<Mutex<SystemTime>>);

impl TestClock {
    /// Creates a clock starting at `now`.
    pub fn new(now: impl Into<SystemTime>) -> Self {
        Self(Arc::new(Mutex::new(now.into())))
    }

    /// Sets the clock to `now`.
    pub fn set(&self, now: impl Into<SystemTime>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = now.into();
    }

    /// Advances the clock by `delta`.
    pub fn advance(&self, delta: Duration) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) += delta;
    }
}

impl Clock for TestClock {
    fn now(&self) -> SystemTime {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Asserts an HTTP problem response status, media type, status field, and error code.
#[expect(clippy::panic, reason = "test assertion helper")]
pub async fn assert_problem(response: Response, status: StatusCode, code: &str) -> Value {
    assert_eq!(response.status(), status);
    assert_eq!(
        response.headers()["content-type"],
        "application/problem+json"
    );
    if status == StatusCode::UNAUTHORIZED {
        assert_eq!(response.headers()["www-authenticate"], "Bearer");
    }
    let Ok(body) = response.json::<Value>().await else {
        panic!("expected problem JSON response body");
    };
    assert_eq!(body["status"], status.as_u16());
    assert_eq!(body["code"], code);
    body
}

/// Builds test fixture text that reads identically in every language.
pub fn verbatim(text: impl Into<String>) -> Message {
    #[expect(clippy::disallowed_methods, reason = "test fixture text")]
    Message::verbatim(text.into())
}

/// Writes a disposable `users.json` file, hashing each distinct password once.
#[expect(clippy::panic, reason = "test fixture writer")]
pub fn write_users_file(path: &Path, users: &[(&str, &str)]) {
    let mut hashes = HashMap::new();
    let mut entries = Vec::with_capacity(users.len());
    for &(username, password) in users {
        if let Entry::Vacant(entry) = hashes.entry(password) {
            let Ok(hash) = fixture_password_hash(password) else {
                panic!("valid fixture password");
            };
            entry.insert(hash);
        }
        entries.push(json!({"username": username, "password_hash": hashes[password]}));
    }
    let Ok(encoded) = serde_json::to_vec(&entries) else {
        panic!("serialize users fixture");
    };
    if let Err(error) = fs::write(path, encoded) {
        panic!("write users fixture: {error}");
    }
}
