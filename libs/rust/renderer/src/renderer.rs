use std::sync::Arc;

use anyhow::Result;
use futures_util::FutureExt;
use futures_util::future::{BoxFuture, ready};
use lorebay_types::Unsupported;
use typed_builder::TypedBuilder;

use crate::Config;

/// Turns a file version into a rich preview.
pub trait PreviewRenderer: Send + Sync {
    fn capabilities(&self) -> PreviewRendererCapabilities;

    fn kinds(&self) -> Vec<PreviewKind>;

    /// Renders the file version that `source` addresses; refuses a kind `kinds` doesn't list.
    fn render<'a>(&'a self, source: &'a str, kind: PreviewKind) -> BoxFuture<'a, Result<Preview>>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PreviewKind {
    Archive,
    Media,
    Office,
    Page,
    Pdf,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Preview {
    pub content_type: String,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PreviewRendererCapabilities {
    pub kinds: Vec<PreviewKind>,
}

/// Renders no kind: files show plain previews.
pub struct NoPreviews;

impl PreviewRenderer for NoPreviews {
    fn capabilities(&self) -> PreviewRendererCapabilities {
        PreviewRendererCapabilities { kinds: Vec::new() }
    }

    fn kinds(&self) -> Vec<PreviewKind> {
        Vec::new()
    }

    fn render<'a>(
        &'a self,
        _source: &'a str,
        _kind: PreviewKind,
    ) -> BoxFuture<'a, Result<Preview>> {
        ready(Err(Unsupported("preview renderer").into())).boxed()
    }
}

pub fn default_preview_renderer(_config: &Config) -> Arc<dyn PreviewRenderer> {
    Arc::new(NoPreviews)
}
