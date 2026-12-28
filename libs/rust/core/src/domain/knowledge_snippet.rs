use crate::search_text::fold_letters;

pub(super) fn matching_snippet(content: &str, word: &str, characters: usize) -> String {
    let trimmed = content.trim();
    let Some(found) = fold_letters(trimmed).find(word) else {
        return trimmed.chars().take(characters).collect();
    };
    let boundaries: Vec<_> = trimmed.char_indices().map(|(index, _)| index).collect();
    let index = boundaries.partition_point(|&end| fold_letters(&trimmed[..end]).len() <= found);
    let start = index.saturating_sub(1 + characters / 3);
    trimmed.chars().skip(start).take(characters).collect()
}
