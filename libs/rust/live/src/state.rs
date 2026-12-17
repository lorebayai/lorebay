use std::fmt::{self, Debug, Formatter};

use anyhow::{Context, Result};
use lorebay_types::{Parts, Released};
use typed_builder::TypedBuilder;

use crate::Hub;

/// What the live stream routes' handlers share.
#[derive(Clone, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct LiveState {
    pub hub: Hub,
    pub released: Released,
}

pub fn state(parts: &Parts) -> Result<LiveState> {
    Ok(LiveState::builder()
        .hub(parts.get::<Hub>().context("missing Hub")?)
        .released(parts.get::<Released>().context("missing Released")?)
        .build())
}

impl Debug for LiveState {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LiveState")
            .field("released", &self.released)
            .finish_non_exhaustive()
    }
}
