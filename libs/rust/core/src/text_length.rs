use typed_builder::TypedBuilder;

#[derive(Clone, Copy, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct OverLimit {
    pub actual: usize,
    pub limit: usize,
}

/// Measures Unicode scalar values, including whitespace.
pub fn check_length(text: &str, limit: usize) -> Result<(), OverLimit> {
    let actual = text.chars().count();
    if actual > limit {
        return Err(OverLimit { actual, limit });
    }
    Ok(())
}

/// Accepts text equal to the stored value regardless of its length.
pub fn check_changed(text: &str, stored: Option<&str>, limit: usize) -> Result<(), OverLimit> {
    if stored == Some(text) {
        return Ok(());
    }
    check_length(text, limit)
}
