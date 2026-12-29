/// The words Lorebay gives a target check that has none; `side` is "at most" or "at least".
pub fn target_sentence(name: &str, side: &str, target: f64, unit: &str) -> String {
    format!("{name} {side} {target} {unit}")
}
