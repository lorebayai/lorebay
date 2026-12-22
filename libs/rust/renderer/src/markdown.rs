use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;

use crate::cut::Cut;
use crate::lines::Span;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockKind {
    Code,
    Heading,
    HtmlAsText,
    Image,
    Item,
    List,
    Paragraph,
    Quote,
    Rule,
    Table,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct MarkdownText {
    pub blocks: Vec<Block>,
    pub cut: Option<Cut>,
    /// The hidden spans among the shown blocks and table cells.
    pub hidden_runs: usize,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Block {
    #[serde(rename = "type")]
    pub kind: BlockKind,
    pub children: Vec<Block>,
    /// The block's own text; an image's alternative text.
    pub spans: Vec<Span>,
    /// A heading's level or a list's depth, from 1.
    #[builder(default = None)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<u32>,
    /// A numbered list's first number.
    #[builder(default = None)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<u64>,
    /// An image's address as written, which no converter fetches.
    #[builder(default = None)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub src: Option<String>,
    /// A table's rows, its header row first, each a list of cells, each a list of spans.
    #[builder(default = None)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rows: Option<Vec<Vec<Vec<Span>>>>,
}
