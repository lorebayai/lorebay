/// A tool's name without one bracketed part at its end: Claude Code adds its connection's name there.
pub fn tool_base_name(name: &str) -> &str {
    let name = name.trim();
    name.strip_suffix(')')
        .and_then(|rest| rest.rsplit_once(" ("))
        .map(|(base, part)| (base.trim_end(), part))
        // A name that is nothing but brackets would be cut down to another such name.
        .filter(|(base, part)| {
            !part.contains(['(', ')']) && !(base.starts_with('(') && base.ends_with(')'))
        })
        .map_or(name, |(base, _)| base)
}

/// The tool to name beside an agent: none when the agent is already named after it,
/// with or without its person, as in `Dana's Codex`.
pub fn tool_beside<'a>(agent: &str, vendor: &'a str) -> Option<&'a str> {
    let named_after = |tool: &str| {
        agent
            .strip_suffix(tool)
            .is_some_and(|person| person.is_empty() || person.ends_with("'s "))
    };
    (!vendor.trim().is_empty() && !named_after(vendor) && !named_after(tool_base_name(vendor)))
        .then_some(vendor)
}
