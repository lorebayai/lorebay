//! The core Web API's handlers.

use error::invalid_json;
use pagination::invalid_query;
pub mod files;

pub use caller::*;
pub use error::*;
pub use local_files::*;
pub use pagination::list_options;
pub use routes::*;
pub use web_api_state::*;

mod agent_files;
mod caller;
mod error;
mod knowledge;
mod local_files;
mod pagination;
mod person_requests;
mod routes;
mod space_members;
mod spaces;
mod tasks;
mod web_api_state;
