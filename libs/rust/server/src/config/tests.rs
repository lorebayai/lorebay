use std::collections::BTreeMap;
use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::fs;
use std::path::Path;

use lorebay_config::{Checks, SectionSources, load_sections};
use lorebay_renderer::SidecarConfig;
use serde::Deserialize;
use serde::de::{
    self, DeserializeSeed, Deserializer, MapAccess, SeqAccess, Visitor, value::StrDeserializer,
};
use serde_json::{Map, Value};
use tempfile::TempDir;

use super::ServerConfig;
use crate::catalogs;

const SERVER_BASELINE: &str = r#"{
  "database_url": "postgres://lorebay:lorebay@127.0.0.1:5432/lorebay",
  "identity": {
    "hash_key": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
    "issuers": [
      {
        "issuer": "https://issuer.example.com",
        "jwks_uri": "https://issuer.example.com/.well-known/jwks.json",
        "audience": "lorebay"
      }
    ]
  }
}"#;

#[derive(Clone, Debug)]
struct PageRow {
    default: Option<String>,
}

#[derive(Clone, Debug, Default)]
struct PageTables {
    server: BTreeMap<String, PageRow>,
    renderer: BTreeMap<String, PageRow>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Section {
    Renderer,
    Server,
    Web,
}

#[derive(Debug)]
struct ProbeStop;

impl Display for ProbeStop {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str("probe stop")
    }
}

impl Error for ProbeStop {}

impl de::Error for ProbeStop {
    fn custom<T: Display>(_msg: T) -> Self {
        Self
    }
}

#[derive(Debug)]
enum ProbeKind {
    EmptyStruct,
    Leaf,
    SeqOfStruct(&'static [&'static str]),
    Struct(&'static [&'static str]),
}

#[derive(Debug)]
struct ProbeOutcome {
    kind: Option<ProbeKind>,
    saw_option: bool,
}

impl ProbeOutcome {
    fn new() -> Self {
        Self {
            kind: None,
            saw_option: false,
        }
    }

    fn set(&mut self, kind: ProbeKind) -> ProbeStop {
        if self.kind.is_none() {
            self.kind = Some(kind);
        }
        ProbeStop
    }
}

struct Probe<'a> {
    prefix: &'a [String],
    depth: usize,
    in_seq_element: bool,
    outcome: &'a mut ProbeOutcome,
}

impl<'a> Probe<'a> {
    fn at_target(&self) -> bool {
        self.depth == self.prefix.len()
    }

    fn leaf<T>(self) -> Result<T, ProbeStop> {
        Err(self.outcome.set(ProbeKind::Leaf))
    }
}

macro_rules! probe_leaf {
    ($($method:ident $(($($arg:ident: $ty:ty),*))?),* $(,)?) => {
        $(
            fn $method<V: Visitor<'de>>(self, $($($arg: $ty,)*)? _visitor: V) -> Result<V::Value, Self::Error> {
                $(let _ = ($($arg,)*);)?
                self.leaf()
            }
        )*
    };
}

impl<'de> Deserializer<'de> for Probe<'_> {
    type Error = ProbeStop;

    probe_leaf!(
        deserialize_bool,
        deserialize_i8,
        deserialize_i16,
        deserialize_i32,
        deserialize_i64,
        deserialize_u8,
        deserialize_u16,
        deserialize_u32,
        deserialize_u64,
        deserialize_f32,
        deserialize_f64,
        deserialize_char,
        deserialize_str,
        deserialize_string,
        deserialize_bytes,
        deserialize_byte_buf,
        deserialize_unit,
        deserialize_map,
        deserialize_identifier,
        deserialize_ignored_any,
        deserialize_unit_struct(_name: &'static str),
        deserialize_tuple(_len: usize),
        deserialize_tuple_struct(_name: &'static str, _len: usize),
        deserialize_enum(_name: &'static str, _variants: &'static [&'static str]),
    );

    fn deserialize_any<V: Visitor<'de>>(self, _visitor: V) -> Result<V::Value, Self::Error> {
        self.leaf()
    }

    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        if self.at_target() {
            self.outcome.saw_option = true;
        }
        visitor.visit_some(self)
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        visitor.visit_newtype_struct(self)
    }

    fn deserialize_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        if self.at_target() {
            let kind = if fields.is_empty() {
                ProbeKind::EmptyStruct
            } else if self.in_seq_element {
                ProbeKind::SeqOfStruct(fields)
            } else {
                ProbeKind::Struct(fields)
            };
            return Err(self.outcome.set(kind));
        }
        let field = self.prefix[self.depth].as_str();
        visitor.visit_map(SingleFieldMap {
            field: Some(field),
            next_prefix: self.prefix,
            next_depth: self.depth + 1,
            outcome: self.outcome,
        })
    }

    fn deserialize_seq<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        if self.at_target() {
            return visitor.visit_seq(SingleElementSeq {
                yielded: false,
                prefix: self.prefix,
                depth: self.depth,
                in_seq_element: true,
                outcome: self.outcome,
            });
        }
        assert_eq!(self.prefix[self.depth], "[]");
        visitor.visit_seq(SingleElementSeq {
            yielded: false,
            prefix: self.prefix,
            depth: self.depth + 1,
            in_seq_element: false,
            outcome: self.outcome,
        })
    }
}

struct SingleFieldMap<'a> {
    field: Option<&'a str>,
    next_prefix: &'a [String],
    next_depth: usize,
    outcome: &'a mut ProbeOutcome,
}

impl<'de> MapAccess<'de> for SingleFieldMap<'_> {
    type Error = ProbeStop;

    fn next_key_seed<K: DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, Self::Error> {
        let Some(field) = self.field.take() else {
            return Ok(None);
        };
        seed.deserialize(StrDeserializer::new(field)).map(Some)
    }

    fn next_value_seed<V: DeserializeSeed<'de>>(
        &mut self,
        seed: V,
    ) -> Result<V::Value, Self::Error> {
        seed.deserialize(Probe {
            prefix: self.next_prefix,
            depth: self.next_depth,
            in_seq_element: false,
            outcome: self.outcome,
        })
    }
}

struct SingleElementSeq<'a> {
    yielded: bool,
    prefix: &'a [String],
    depth: usize,
    in_seq_element: bool,
    outcome: &'a mut ProbeOutcome,
}

impl<'de> SeqAccess<'de> for SingleElementSeq<'_> {
    type Error = ProbeStop;

    fn next_element_seed<T: DeserializeSeed<'de>>(
        &mut self,
        seed: T,
    ) -> Result<Option<T::Value>, Self::Error> {
        if self.yielded {
            return Ok(None);
        }
        self.yielded = true;
        seed.deserialize(Probe {
            prefix: self.prefix,
            depth: self.depth,
            in_seq_element: self.in_seq_element,
            outcome: self.outcome,
        })
        .map(Some)
    }
}

#[test]
fn configuration_page_lists_every_setting_with_code_defaults() {
    let page = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../docs/reference/server-owners/configuration.md");
    let markdown =
        fs::read_to_string(&page).expect("read docs/reference/server-owners/configuration.md");
    let tables = parse_page_tables(&markdown);

    let server_keys = collect_keys::<ServerConfig>(true);
    let renderer_keys = collect_keys::<SidecarConfig>(false);
    assert_keys_match("server", &tables.server, &server_keys);
    assert_keys_match("renderer", &tables.renderer, &renderer_keys);

    let temp = TempDir::new().expect("temp dir");
    verify_server(temp.path(), &tables.server, &server_keys);
    verify_renderer(temp.path(), &tables.renderer, &renderer_keys);
}

fn parse_page_tables(markdown: &str) -> PageTables {
    let mut tables = PageTables::default();
    let mut section = Section::Server;
    for (line_no, raw) in markdown.lines().enumerate() {
        let line = raw.trim();
        if let Some(heading) = line.strip_prefix("## ") {
            section = match heading.trim() {
                "Preview renderer" => Section::Renderer,
                "Web" => Section::Web,
                _ => Section::Server,
            };
            continue;
        }
        if section == Section::Web || !line.starts_with('|') {
            continue;
        }
        let Some((key, row)) = parse_table_row(line, line_no + 1) else {
            continue;
        };
        let target = match section {
            Section::Renderer => &mut tables.renderer,
            Section::Server => &mut tables.server,
            Section::Web => continue,
        };
        assert!(
            target.insert(key.clone(), row).is_none(),
            "duplicate key {key} on line {}",
            line_no + 1
        );
    }
    tables
}

fn parse_table_row(line: &str, line_no: usize) -> Option<(String, PageRow)> {
    let cells: Vec<&str> = line.trim_matches('|').split('|').map(str::trim).collect();
    if cells.len() < 2 {
        return None;
    }
    let first = cells[0];
    if first == "Key" || first.chars().all(|c| matches!(c, '-' | ':' | ' ')) {
        return None;
    }
    let key = single_backticked(first)
        .unwrap_or_else(|| panic!("line {line_no}: key cell must be one backticked key: {first}"));
    let default = single_backticked(cells[1]);
    Some((key, PageRow { default }))
}

fn single_backticked(cell: &str) -> Option<String> {
    let inner = cell.trim().strip_prefix('`')?.strip_suffix('`')?;
    (!inner.is_empty() && !inner.contains('`')).then(|| inner.to_owned())
}

fn collect_keys<T: for<'de> Deserialize<'de>>(with_bot_check: bool) -> BTreeMap<String, bool> {
    let mut keys = BTreeMap::new();
    let mut queue = vec![Vec::new()];
    while let Some(prefix) = queue.pop() {
        if with_bot_check && prefix.as_slice() == ["bot_check"] {
            keys.insert("bot_check.provider".to_owned(), false);
            keys.insert("bot_check.site_key".to_owned(), true);
            keys.insert("bot_check.secret_key".to_owned(), true);
            continue;
        }
        let outcome = probe_path::<T>(&prefix);
        match outcome.kind.expect("probe outcome recorded") {
            ProbeKind::EmptyStruct => {}
            ProbeKind::Leaf => {
                keys.insert(format_key(&prefix), outcome.saw_option);
            }
            ProbeKind::Struct(fields) => {
                push_children(&mut queue, &prefix, fields, false);
            }
            ProbeKind::SeqOfStruct(fields) => {
                push_children(&mut queue, &prefix, fields, true);
            }
        }
    }
    keys
}

fn push_children(
    queue: &mut Vec<Vec<String>>,
    prefix: &[String],
    fields: &[&'static str],
    seq: bool,
) {
    for &field in fields.iter().rev() {
        let mut next = prefix.to_vec();
        if seq {
            next.push("[]".to_owned());
        }
        next.push(field.to_owned());
        queue.push(next);
    }
}

fn probe_path<T: for<'de> Deserialize<'de>>(prefix: &[String]) -> ProbeOutcome {
    let mut outcome = ProbeOutcome::new();
    let _ = T::deserialize(Probe {
        prefix,
        depth: 0,
        in_seq_element: false,
        outcome: &mut outcome,
    });
    outcome
}

fn format_key(segments: &[String]) -> String {
    let mut out = String::new();
    for segment in segments {
        if segment == "[]" {
            out.push_str("[]");
        } else {
            if !out.is_empty() {
                out.push('.');
            }
            out.push_str(segment);
        }
    }
    out
}

fn assert_keys_match(label: &str, page: &BTreeMap<String, PageRow>, code: &BTreeMap<String, bool>) {
    let missing: Vec<&str> = code
        .keys()
        .filter(|key| !page.contains_key(*key))
        .map(String::as_str)
        .collect();
    let extra: Vec<&str> = page
        .keys()
        .filter(|key| !code.contains_key(*key))
        .map(String::as_str)
        .collect();
    assert!(
        missing.is_empty() && extra.is_empty(),
        "{label} keys mismatch:\n  missing from page: {missing:?}\n  extra on page: {extra:?}"
    );
}

fn verify_server(dir: &Path, rows: &BTreeMap<String, PageRow>, code_keys: &BTreeMap<String, bool>) {
    let baseline: Value = serde_json::from_str(SERVER_BASELINE).expect("valid server baseline");
    let (numbers_value, setup_value) = build_split_values(&baseline, rows, code_keys);

    let empty_config = load_json::<ServerConfig>(dir, "server-empty.json", &baseline, "LOREBAY");
    let numbers_config =
        load_json::<ServerConfig>(dir, "server-numbers.json", &numbers_value, "LOREBAY");
    let setup_config = load_json::<ServerConfig>(dir, "server-setup.json", &setup_value, "LOREBAY");

    let cats = catalogs(None);
    let mut empty_checks = Checks::new(Vec::new());
    let empty_built = empty_config.check_parts(&mut empty_checks.root(), &cats);
    empty_checks.finish().expect("empty server checks");

    let mut numbers_checks = Checks::new(Vec::new());
    let numbers_built = numbers_config.check_parts(&mut numbers_checks.root(), &cats);
    numbers_checks.finish().expect("numbers server checks");

    // `Checked::quoted` records whether a duration came from JSON rather than an unset default.
    let numbers_debug = format!("{numbers_built:?}").replace(", quoted: true,", ", quoted: false,");
    assert_eq!(numbers_debug, format!("{empty_built:?}"));
    assert_eq!(
        numbers_config.http.accept_language_entries(),
        empty_config.http.accept_language_entries()
    );
    assert_eq!(
        numbers_config.org.name_or_default(),
        empty_config.org.name_or_default()
    );
    assert_eq!(
        numbers_config.org.slug_or_default(),
        empty_config.org.slug_or_default()
    );
    assert_eq!(
        format!("{:?}", numbers_config.bases.resolve()),
        format!("{:?}", empty_config.bases.resolve())
    );
    assert_eq!(format!("{setup_config:?}"), format!("{empty_config:?}"));
}

fn verify_renderer(
    dir: &Path,
    rows: &BTreeMap<String, PageRow>,
    code_keys: &BTreeMap<String, bool>,
) {
    let baseline = Value::Object(Map::new());
    let (numbers_value, setup_value) = build_split_values(&baseline, rows, code_keys);

    let empty_config =
        load_json::<SidecarConfig>(dir, "renderer-empty.json", &baseline, "LOREBAY_RENDERER");
    let numbers_config = load_json::<SidecarConfig>(
        dir,
        "renderer-numbers.json",
        &numbers_value,
        "LOREBAY_RENDERER",
    );
    let setup_config =
        load_json::<SidecarConfig>(dir, "renderer-setup.json", &setup_value, "LOREBAY_RENDERER");

    let mut empty_checks = Checks::new(Vec::new());
    let empty_settings = empty_config.check(&mut empty_checks.root());
    empty_checks.finish().expect("empty renderer checks");

    let mut numbers_checks = Checks::new(Vec::new());
    let numbers_settings = numbers_config.check(&mut numbers_checks.root());
    numbers_checks.finish().expect("numbers renderer checks");

    assert_eq!(
        format!("{numbers_settings:?}"),
        format!("{empty_settings:?}")
    );
    assert_eq!(format!("{setup_config:?}"), format!("{empty_config:?}"));
}

fn build_split_values(
    baseline: &Value,
    rows: &BTreeMap<String, PageRow>,
    code_keys: &BTreeMap<String, bool>,
) -> (Value, Value) {
    let mut numbers = baseline.clone();
    let mut setup = baseline.clone();
    for (key, row) in rows {
        let Some(literal) = &row.default else {
            continue;
        };
        let target = if code_keys[key] {
            &mut numbers
        } else {
            &mut setup
        };
        insert_path(target, key, parse_literal(literal));
    }
    (numbers, setup)
}

fn parse_literal(literal: &str) -> Value {
    if literal == "true" {
        return Value::Bool(true);
    }
    if literal == "false" {
        return Value::Bool(false);
    }
    if let Ok(number) = literal.parse::<i64>() {
        return Value::Number(number.into());
    }
    if literal.starts_with('[') || literal.starts_with('{') {
        return serde_json::from_str(literal)
            .unwrap_or_else(|err| panic!("invalid JSON literal {literal}: {err}"));
    }
    Value::String(literal.to_owned())
}

fn insert_path(root: &mut Value, path: &str, value: Value) {
    let mut current = root;
    let segments: Vec<&str> = path.split('.').collect();
    for (index, segment) in segments.iter().enumerate() {
        let is_last = index + 1 == segments.len();
        if let Some(array_name) = segment.strip_suffix("[]") {
            let obj = current.as_object_mut().expect("object parent");
            let entry = obj
                .entry(array_name)
                .or_insert_with(|| Value::Array(vec![Value::Object(Map::new())]));
            let arr = entry.as_array_mut().expect("array entry");
            if arr.is_empty() {
                arr.push(Value::Object(Map::new()));
            }
            current = &mut arr[0];
        } else if is_last {
            current
                .as_object_mut()
                .expect("object parent")
                .insert((*segment).to_owned(), value);
            return;
        } else {
            let obj = current.as_object_mut().expect("object parent");
            current = obj
                .entry(*segment)
                .or_insert_with(|| Value::Object(Map::new()));
        }
    }
}

fn load_json<T: for<'de> Deserialize<'de>>(
    dir: &Path,
    name: &str,
    value: &Value,
    prefix: &str,
) -> T {
    let path = dir.join(name);
    let text = serde_json::to_string_pretty(value).expect("serialize JSON");
    fs::write(&path, text).expect("write JSON");
    let loaded = load_sections::<T>(
        &SectionSources::builder()
            .env_prefix(prefix)
            .json_file(path)
            .build(),
    )
    .unwrap_or_else(|err| panic!("load {name}: {err}"));
    assert!(
        loaded.unknown.is_empty(),
        "{name} had unknown keys: {:?}",
        loaded.unknown
    );
    loaded.settings
}
