use std::collections::HashSet;

use typed_builder::TypedBuilder;

use crate::Surface;

/// The surfaces released on this server; absent surfaces are off.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Released {
    surfaces: HashSet<Surface>,
}

impl Released {
    pub fn contains(&self, surface: Surface) -> bool {
        self.surfaces.contains(&surface)
    }
}
