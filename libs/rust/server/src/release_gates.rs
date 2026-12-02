use std::sync::Arc;

use typed_builder::TypedBuilder;

use crate::Config;

/// Says which surfaces are on.
pub trait ReleaseGates: Send + Sync {
    fn capabilities(&self) -> ReleaseGatesCapabilities;

    fn released(&self, surface: Surface) -> bool;

    /// The surfaces this gate set knows.
    fn surfaces(&self) -> Vec<Surface>;
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ReleaseGatesCapabilities {
    pub surfaces: Vec<Surface>,
}

/// Names a part of the product that release gates turn on or off.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Surface(pub &'static str);

pub struct AllReleased;

impl ReleaseGates for AllReleased {
    fn capabilities(&self) -> ReleaseGatesCapabilities {
        ReleaseGatesCapabilities {
            surfaces: Vec::new(),
        }
    }

    fn released(&self, _surface: Surface) -> bool {
        true
    }

    fn surfaces(&self) -> Vec<Surface> {
        Vec::new()
    }
}

pub fn default_release_gates(_config: &Config) -> Arc<dyn ReleaseGates> {
    // TODO(#347): return Core's release table with config overrides.
    Arc::new(AllReleased)
}
