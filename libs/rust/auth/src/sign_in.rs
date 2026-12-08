use std::sync::Arc;

use axum::Router;
use typed_builder::TypedBuilder;

use crate::{AuthState, Config};

/// One way a person proves who they are.
pub trait SignInMethod: Send + Sync {
    fn capabilities(&self) -> SignInCapabilities;

    fn name(&self) -> &str;

    fn routes(&self) -> Router<AuthState>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SignInKind {
    DeviceCode,
    EmailLink,
    Oidc,
    Passkey,
    Password,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SignInCapabilities {
    pub kind: SignInKind,
    /// The configured providers of an `Oidc` method; empty for the others.
    pub providers: Vec<OidcProvider>,
}

/// One configured OIDC provider, as discovery lists it.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct OidcProvider {
    pub id: String,
    pub name: String,
}

pub fn default_sign_in_methods(_config: &Config) -> Vec<Arc<dyn SignInMethod>> {
    vec![
        Arc::new(BuiltInSignIn::Password),
        Arc::new(BuiltInSignIn::DeviceCode),
    ]
}

enum BuiltInSignIn {
    DeviceCode,
    Password,
}

impl SignInMethod for BuiltInSignIn {
    fn capabilities(&self) -> SignInCapabilities {
        let kind = match self {
            Self::DeviceCode => SignInKind::DeviceCode,
            Self::Password => SignInKind::Password,
        };
        SignInCapabilities::builder()
            .kind(kind)
            .providers(Vec::new())
            .build()
    }

    fn name(&self) -> &str {
        match self {
            Self::DeviceCode => "device_code",
            Self::Password => "password",
        }
    }

    fn routes(&self) -> Router<AuthState> {
        // Auth's `routes()` and `oauth_routes()` mount password and device-code routes on their listeners.
        Router::new()
    }
}
