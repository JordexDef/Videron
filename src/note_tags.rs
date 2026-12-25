//! Shared by the editor's hit testing, text paint and saved tag index.
//! As in frontend/note-tags.js, offsets refer to the unmodified text. GPUI
//! needs UTF-8 bytes, including '#', even when lowercasing changes the length.
use regex::Regex;
use serde_json::Value;
use std::{ops::Range, sync::LazyLock};

static URL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)(?:\p{L}[a-z0-9_+.-]*://|mailto:|www\.)[^\s<>"']+"#).unwrap()
});
static TAG: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:^|[^\p{L}\p{N}_])#([\p{L}\p{N}_][\p{L}\p{N}_/-]*)").unwrap());

pub fn tag_ranges(text: &str) -> Vec<(Range<usize>, String)> {
    if !text.contains('#') {
        return vec![];
    }
    matches(text).collect()
}

// Indexing a large pasted document can discard duplicates as it scans, with
// no intermediate allocation for every occurrence of the same tag.
pub(crate) fn matches(text: &str) -> impl Iterator<Item = (Range<usize>, String)> + '_ {
    let mut urls = URL.find_iter(text).peekable();
    TAG.captures_iter(text).filter_map(move |capture| {
        let tag = capture.get(1).unwrap();
        let start = tag.start() - 1;
        if text[..start].ends_with(['/', '\\', '#']) {
            return None;
        }
        while urls.peek().is_some_and(|url| start >= url.end()) {
            urls.next();
        }
        urls.peek()
            .is_none_or(|url| start < url.start())
            .then(|| (start..tag.end(), tag.as_str().to_lowercase()))
    })
}

pub(crate) fn canonical(name: &str) -> String {
    name.strip_prefix('#').unwrap_or(name).to_lowercase()
}

pub(crate) fn prose_run(run: &Value) -> bool {
    !crate::legacy_note::private(run)
        && ["href", "folderPath"]
            .iter()
            .all(|key| run[*key].as_str().is_none_or(str::is_empty))
}

/// Formatting does not interrupt a tag. Links are hard boundaries, as are
/// private runs. Don't treat a stale layout as a valid source of hit targets.
pub fn block_tag_ranges(block: &Value, text: &str) -> Vec<(Range<usize>, String)> {
    if !text.contains('#')
        || crate::legacy_note::private(block)
        || !matches!(
            block["type"].as_str(),
            Some("paragraph" | "heading" | "subheading" | "quote")
        )
    {
        return vec![];
    }
    let mut ranges = Vec::new();
    let mut collect = |start, end| {
        ranges.extend(
            matches(&text[start..end])
                .map(|(range, tag)| (range.start + start..range.end + start, tag)),
        );
    };
    let mut start = 0;
    let mut cursor = 0;
    for run in block["runs"].as_array().into_iter().flatten() {
        let value = run["text"].as_str().unwrap_or_default();
        let end = cursor + value.len();
        if text.get(cursor..end) != Some(value) {
            return vec![];
        }
        if !prose_run(run) {
            collect(start, cursor);
            start = end;
        }
        cursor = end;
    }
    if cursor != text.len() {
        return vec![];
    }
    collect(start, cursor);
    ranges
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn unicode_tags_and_url_boundaries_match_go() {
        let text = "🎨 Проект: #Эскиз/Этап-2, (#идея) и x#слитно. #İ #_7";
        assert_eq!(
            tag_ranges(text)
                .into_iter()
                .map(|(range, tag)| (&text[range], tag))
                .collect::<Vec<_>>(),
            [
                ("#Эскиз/Этап-2", "эскиз/этап-2".into()),
                ("#идея", "идея".into()),
                ("#İ", "i\u{307}".into()),
                ("#_7", "_7".into())
            ]
        );
        let urls = r#"https://host/#one https://host/q=#two WWW.test.com/#three /a/#four #пять
                    mailto:test?q=#six ##heading c:\#folder ftp://host?q=#seven""#;
        assert_eq!(
            tag_ranges(urls)
                .into_iter()
                .map(|(_, tag)| tag)
                .collect::<Vec<_>>(),
            ["пять"]
        );
    }

    #[test]
    fn tags_span_formatting_but_never_links_or_stale_text() {
        let block = json!({"type":"heading","runs":[
            {"text":"✍ #про","bold":true}, {"text":"ект","italic":true},
            {"text":"#skip","href":"https://host"}, {"text":"#мир\n#ещё"},
            {"text":"#путь","folderPath":"D:/tmp"}
        ]});
        let text = "✍ #проект#skip#мир\n#ещё#путь";
        assert_eq!(
            block_tag_ranges(&block, text)
                .into_iter()
                .map(|(r, _)| &text[r])
                .collect::<Vec<_>>(),
            ["#проект", "#мир", "#ещё"]
        );
        assert!(block_tag_ranges(&block, "#changed").is_empty());
    }
}
