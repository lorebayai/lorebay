use anyhow::{Context, Result};
use lorebay_renderer::{
    Facts, FileKind, PreviewKind, PreviewRenderer, RenderRequest, RendererClient, RenditionKind,
    SIDECAR_KINDS, read_pack,
};
use reqwest::Client;
use serde_json::{Value, json};
use wiremock::MockServer;

use crate::helpers::{
    RENDERER_IMAGE, TEST_CONCURRENCY, Target, TestSidecar, assert_unrenderable, collect_render,
    image_output, pack_part, post_render, render_request, serve_source,
};

#[tokio::test]
async fn render_archive_lists_zip_and_tar_entries() -> Result<()> {
    assert!(
        SIDECAR_KINDS.contains(&PreviewKind::Archive),
        "the image offers archive listings"
    );
    let app = TestSidecar::start(RENDERER_IMAGE, TEST_CONCURRENCY).await?;
    let client = app.client()?;
    let source = MockServer::start().await;

    let zip = image_output(ZIP_SCRIPT, b"").await?;
    let mut request = archive_request(&source, ZIP_ROUTE, zip, LISTING_BOUND).await?;
    request.extension = Some("../../x".to_owned());
    let (listing, facts) = render_listing(&client, &request).await?;
    assert_eq!(
        by_path(listing)?,
        json!({
            "entries_total": 4,
            "entries": [
                {"path": "notes/", "size": 0, "kind": "folder"},
                {"path": "notes/a b.txt", "size": 5, "kind": "file"},
                {"path": "notes/empty/", "size": 0, "kind": "folder"},
                {"path": "notes/odd\nname.txt", "size": 1, "kind": "file"},
            ],
            "cut": null,
        }),
        "a path-shaped extension never reaches a file name, and names keep the bytes bsdtar escapes"
    );
    assert_entries_fact(&facts, 4);

    for (script, route, expected, rationale) in LISTED_PATHS {
        let archive = image_output(script, b"").await?;
        let request = archive_request(&source, route, archive, LISTING_BOUND).await?;
        let (listing, facts) = render_listing(&client, &request).await?;
        assert_eq!(paths(&listing)?, expected, "{rationale}");
        assert_entries_fact(&facts, u64::try_from(expected.len())?);
    }

    let big_zip = image_output(BIG_ZIP_SCRIPT, b"").await?;
    let request = archive_request(&source, BIG_ZIP_ROUTE, big_zip, LISTING_BOUND).await?;
    let (listing, facts) = render_listing(&client, &request).await?;
    assert_eq!(
        listing,
        json!({
            "entries_total": 1,
            "entries": [{"path": "big", "size": 3_221_225_472_u64, "kind": "file"}],
            "cut": null,
        }),
        "no entry is written to disk, so one larger than the sandbox's scratch still lists"
    );
    assert_entries_fact(&facts, 1);
    app.stop().await
}

#[tokio::test]
async fn render_archive_fails_when_listing_passes_bound() -> Result<()> {
    let app = TestSidecar::start(RENDERER_IMAGE, TEST_CONCURRENCY).await?;
    let source = MockServer::start().await;
    let http = Client::new();

    let zip = image_output(ZIP_SCRIPT, b"").await?;
    let request = archive_request(&source, ZIP_ROUTE, zip, 100).await?;
    assert_unrenderable(post_render(&http, &app.base, &request).await?, "failed").await?;

    let words = NOT_AN_ARCHIVE.to_vec();
    let request = archive_request(&source, WORDS_ROUTE, words, LISTING_BOUND).await?;
    assert_unrenderable(post_render(&http, &app.base, &request).await?, "failed").await?;
    app.stop().await
}

async fn archive_request(
    source: &MockServer,
    route: &'static str,
    archive: Vec<u8>,
    bound: u64,
) -> Result<RenderRequest> {
    let target = Target::builder()
        .route(route)
        .kind(PreviewKind::Archive)
        .file_kind(FileKind::Archive)
        .rendition_kind(RenditionKind::Listing)
        .build();
    let size = archive.len();
    serve_source(source, route, archive).await;
    render_request(source, target, size, bound)
}

async fn render_listing(
    client: &RendererClient,
    request: &RenderRequest,
) -> Result<(Value, Facts)> {
    let (pack, facts) = collect_render(client.render(request).await?).await?;
    let names: Vec<_> = read_pack(&pack)?
        .into_iter()
        .map(|part| part.name)
        .collect();
    assert_eq!(
        names,
        ["listing"],
        "a listing is one part named after its kind"
    );
    let (media_type, bytes) = pack_part(&pack, "listing")?;
    assert_eq!(media_type, "application/json", "the listing reads as JSON");
    Ok((serde_json::from_slice(&bytes)?, facts))
}

fn assert_entries_fact(facts: &Facts, total: u64) {
    assert_eq!(
        facts,
        &Facts {
            entries: Some(total),
            ..Facts::default()
        },
        "the facts count every entry"
    );
}

fn entries(listing: &Value) -> Result<&Vec<Value>> {
    listing["entries"]
        .as_array()
        .context("a listing holds its entries")
}

fn paths(listing: &Value) -> Result<Vec<&str>> {
    entries(listing)?
        .iter()
        .map(|entry| entry["path"].as_str().context("each entry has a path"))
        .collect()
}

/// Orders a listing's entries by path, since bsdtar lists a zip in its own order.
fn by_path(mut listing: Value) -> Result<Value> {
    listing["entries"]
        .as_array_mut()
        .context("a listing holds its entries")?
        .sort_by(|left, right| left["path"].as_str().cmp(&right["path"].as_str()));
    Ok(listing)
}

const BIG_ZIP_ROUTE: &str = "/render-sources/big-zip";
const BIG_ZIP_SCRIPT: &str = "truncate -s 3G big && bsdtar -cf - --format=zip big";
const CPIO_ROUTE: &str = "/render-sources/cpio";
const CPIO_SCRIPT: &str = "mkdir h && printf data > h/a && ln h/a 'h/a link to b' \
    && printf 'h/a\\nh/a link to b\\n' | bsdtar -cf - --format=newc -T -";
const LISTED_PATHS: [(&str, &str, &[&str], &str); 4] = [
    (
        TAR_SCRIPT,
        TAR_ROUTE,
        &["../up.txt", "/etc/hostname"],
        "paths are listed as given, never resolved",
    ),
    (
        CPIO_SCRIPT,
        CPIO_ROUTE,
        &["h/a", "h/a link to b"],
        "a cpio hardlink lists under its own name, not its target's, even when that name holds ` link to `",
    ),
    (
        SYMLINK_SCRIPT,
        SYMLINK_ROUTE,
        &["draft -> final", "link"],
        "a symlink lists under its own name, even when that name or its target holds ` -> `",
    ),
    (
        MTREE_SCRIPT,
        MTREE_ROUTE,
        &["./a -> b", "./plain"],
        "a symlink without a target keeps a name that holds ` -> `",
    ),
];
const LISTING_BOUND: u64 = 8_000_000;
const MTREE_ROUTE: &str = "/render-sources/mtree";
const MTREE_SCRIPT: &str =
    "printf '#mtree\\n./a\\\\040->\\\\040b type=link\\n./plain type=link link=t\\n'";
const NOT_AN_ARCHIVE: &[u8] = b"plain words, not an archive\n";
const SYMLINK_ROUTE: &str = "/render-sources/symlinks";
const SYMLINK_SCRIPT: &str = "ln -s target 'draft -> final' && ln -s 'a -> b' link \
    && bsdtar -cf - --format=pax 'draft -> final' link";
const TAR_ROUTE: &str = "/render-sources/tar";
const TAR_SCRIPT: &str = "mkdir -p w/in && printf abc > w/up.txt && cd w/in \
    && bsdtar -cPf - --format=pax ../up.txt /etc/hostname";
const WORDS_ROUTE: &str = "/render-sources/words";
const ZIP_ROUTE: &str = "/render-sources/zip";
const ZIP_SCRIPT: &str = "mkdir -p notes/empty && printf hello > 'notes/a b.txt' \
    && printf x > \"$(printf 'notes/odd\\nname.txt')\" && bsdtar -cf - --format=zip notes";
