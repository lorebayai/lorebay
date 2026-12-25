use std::fs::write;
use std::path::Path;

use image::load_from_memory;

use crate::Facts;
use crate::convert::{ConvertError, Converted, failed};
use crate::job::ConvertLimits;
use crate::pack::{Pack, write_pack};
use crate::raster::{STILL_WIDTH, add_still, encode_png, fit_width};
use crate::scriptless::scriptless_html;
use crate::tool::{SCRATCH, Tool, read_capped};

/// One part, `scriptless`: the page's HTML as `scriptless_html` cleans it, in UTF-8. No facts.
pub(crate) fn scriptless(source: &[u8]) -> Result<Converted, ConvertError> {
    let mut pack = Pack::default();
    pack.part(SCRIPTLESS_PART, HTML, scriptless_html(source)?);
    Ok(Converted::builder()
        .pack(write_pack(pack).map_err(failed)?)
        .facts(Facts::default())
        .build())
}

/// The page's 1,280 × 800 window, as headless Chromium shows it once the page loads or after 5 seconds, in PNG at
/// 240, 480 and 960 px wide. The facts give the largest's size. Fails when Chromium writes no screenshot within
/// `page_time`, as when a script never yields.
pub(crate) fn still(source: &[u8], limits: &ConvertLimits) -> Result<Converted, ConvertError> {
    let page = Path::new(SCRATCH).join(PAGE_FILE);
    let screenshot = Path::new(SCRATCH).join(SCREENSHOT_FILE);
    write(&page, source).map_err(failed)?;
    Tool::new(CHROMIUM)
        .args(CHROMIUM_FLAGS)
        .args([
            format!("--screenshot={}", screenshot.display()),
            format!("file://{}", page.display()),
        ])
        // `--timeout` never fires while a script holds the page, so the converter ends Chromium itself.
        .run(limits.page_time, limits.tool_poll)?;
    // Chromium exits with an error when the page's load passes its 5-second timeout, yet still writes the screenshot;
    // it exits with success when the page's renderer runs out of memory, and writes none.
    if !screenshot.is_file() {
        return Err(failed("chromium wrote no screenshot"));
    }
    let image = load_from_memory(&read_capped(&screenshot, SCREENSHOT_LIMIT)?).map_err(failed)?;
    let mut pack = Pack::default();
    let (width, height) =
        add_still(&mut pack, fit_width(image, STILL_WIDTH), encode_png).map_err(failed)?;
    Ok(Converted::builder()
        .pack(write_pack(pack).map_err(failed)?)
        .facts(Facts::builder().width(width).height(height).build())
        .build())
}

// Debian's `/usr/bin` wrapper runs this without `exec`, so a kill past the limit would end only the shell.
const CHROMIUM: &str = "/usr/lib/chromium/chromium-headless-shell";
const CHROMIUM_FLAGS: [&str; 13] = [
    "--headless",
    // The container is the sandbox: its seccomp profile denies the user namespaces Chromium's own sandbox needs.
    "--no-sandbox",
    "--no-zygote",
    "--disable-gpu",
    "--disable-dev-shm-usage",
    "--disable-crash-reporter",
    "--disable-breakpad",
    "--no-first-run",
    "--mute-audio",
    "--hide-scrollbars",
    "--user-data-dir=/scratch/chromium",
    "--window-size=1280,800",
    "--timeout=5000",
];
const HTML: &str = "text/html; charset=utf-8";
// Chromium reads the file as HTML by its name, whatever the request's extension.
const PAGE_FILE: &str = "page.html";
const SCREENSHOT_FILE: &str = "page.png";
// Holds an incompressible 1,280 × 800 screenshot, about 4.1 MB with alpha, with room to spare.
const SCREENSHOT_LIMIT: u64 = 8 << 20;
const SCRIPTLESS_PART: &str = "scriptless";
