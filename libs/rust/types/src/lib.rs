pub use bases::*;
pub use clock::*;
pub use cursor::*;
pub use file_version::*;
pub use hash::*;
pub use hidden_text::*;
pub use links::*;
pub use parts::*;
pub use problem_code::*;
pub use reference::*;
pub use released::*;
pub use reserved::*;
pub use secret::*;
pub use surface::*;
pub use target_sentence::*;
pub use text_ceilings::*;
pub use time::*;
pub use tool_names::*;
pub use unix_millis::*;
pub use unsupported::*;

use std::time::Duration;

/// The delay an answer asks for when the server is busy, unless its settings say another.
pub const DEFAULT_RETRY_BUSY: Duration = Duration::from_secs(1);

/// Disclosure shown when reading or saving Personal context.
pub const PERSONAL_CONTEXT_DISCLOSURE: &str = "Tools that post only to you in this space receive this text automatically, including tools already connected. Review or disconnect them in My agents. Each tool's own data terms apply.";

mod bases;
mod clock;
mod cursor;
mod file_version;
mod hash;
mod hidden_text;
mod links;
mod parts;
mod problem_code;
mod reference;
mod released;
mod reserved;
mod secret;
mod surface;
mod target_sentence;
mod text_ceilings;
mod time;
mod tool_names;
mod unix_millis;
mod unsupported;
