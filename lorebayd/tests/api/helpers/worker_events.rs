use std::collections::HashMap;

use serde_json::Value;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::ChildStderr;
use tokio::sync::mpsc;

pub type WorkerEvent = HashMap<String, String>;

pub async fn read_worker_events(stderr: ChildStderr, events: mpsc::UnboundedSender<WorkerEvent>) {
    let mut lines = BufReader::new(stderr).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        if let Ok(entry) = serde_json::from_str::<Value>(&line)
            && entry["target"]
                .as_str()
                .is_some_and(|target| target.starts_with("lorebayd::worker::"))
            && let Some(fields) = entry["fields"].as_object()
        {
            let fields = fields
                .iter()
                .map(|(key, value)| {
                    let value = value.as_str().map_or_else(|| value.to_string(), str::to_owned);
                    (key.clone(), value)
                })
                .collect();
            let _ = events.send(fields);
        }
    }
}
