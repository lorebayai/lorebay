use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::fs;
use std::path::Path;

use lorebay_testkit::fixture_password_hash;
use serde_json::json;

pub async fn write_users(path: &Path, users: &[(&str, &str)]) {
    let mut hashes = HashMap::new();
    let mut entries = Vec::new();
    for &(username, password) in users {
        if let Entry::Vacant(entry) = hashes.entry(password) {
            entry.insert(fixture_password_hash(password).unwrap());
        }
        entries.push(json!({"username": username, "password_hash": hashes[password]}));
    }
    fs::write(path, serde_json::to_vec(&entries).unwrap()).unwrap();
}
