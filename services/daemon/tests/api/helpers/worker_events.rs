use std::collections::HashMap;

use serde_json::Value;
use tokio::sync::mpsc;

pub type WorkerEvent = HashMap<String, String>;

pub fn record_worker_event(line: &str, events: &mpsc::UnboundedSender<WorkerEvent>) -> bool {
    if let Ok(entry) = serde_json::from_str::<Value>(line)
        && entry["target"].as_str().is_some_and(|target| {
            target.starts_with("lorebay_daemon::worker::")
                || target == "lorebay_auth::jobs"
                || target == "lorebay_server::org_directory"
                || target == "lorebay_server::listeners"
                    && entry["fields"]["message"] == "listening"
        })
        && let Some(fields) = entry["fields"].as_object()
    {
        let fields = fields
            .iter()
            .map(|(key, value)| {
                let value = value
                    .as_str()
                    .map_or_else(|| value.to_string(), str::to_owned);
                (key.clone(), value)
            })
            .collect();
        let _ = events.send(fields);
        return true;
    }
    false
}
