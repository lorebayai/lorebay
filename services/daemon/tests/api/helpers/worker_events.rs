use std::collections::HashMap;

use serde_json::Value;
use tokio::sync::mpsc;

pub type WorkerEvent = HashMap<String, String>;

/// The member that carries a line of plain text, which the server writes for its operator.
pub const PRINTED_LINE: &str = "printed_line";

pub fn record_worker_event(line: &str, events: &mpsc::UnboundedSender<WorkerEvent>) -> bool {
    let Ok(entry) = serde_json::from_str::<Value>(line) else {
        let _ = events.send(HashMap::from([(PRINTED_LINE.to_owned(), line.to_owned())]));
        return true;
    };
    if entry["target"].as_str().is_some_and(|target| {
        target.starts_with("lorebay_daemon::worker::")
            || target == "lorebay_core::domain::previews::dispatch"
            || target == "lorebay_auth::jobs"
            || target == "lorebay_jobs::retention"
            || target == "lorebay_server::preview_grants::retention"
            || target == "lorebay_server::org_directory"
            || target == "lorebay_server::builder"
            || target == "lorebay_server::listeners" && entry["fields"]["message"] == "listening"
    }) && let Some(fields) = entry["fields"].as_object()
    {
        let mut collected: HashMap<String, String> = fields
            .iter()
            .map(|(key, value)| {
                let value = value
                    .as_str()
                    .map_or_else(|| value.to_string(), str::to_owned);
                (key.clone(), value)
            })
            .collect();
        if !collected.contains_key("level")
            && let Some(level) = entry["level"].as_str()
        {
            collected.insert("level".to_owned(), level.to_owned());
        }
        let _ = events.send(collected);
        return true;
    }
    false
}
