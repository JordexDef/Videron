//! Panel-local history for Ctrl+F and Ctrl+H (NAV-094). Only submitted
//! field values belong here. No note IDs, document snapshots or persistence.
use zeroize::Zeroizing;

const LIMIT: usize = 20;
// Pasting a large replacement must not pin up to 20 document-sized copies.
const MAX_ENTRY_BYTES: usize = 64 * 1024;

#[derive(Default)]
pub(crate) struct FindHistory {
    query: Field,
    replacement: Field,
}

#[derive(Default)]
struct Field {
    // Oldest first. Moving an entry to the end shifts at most 19 string
    // handles. Keep even a large pattern's allocation when reusing it.
    entries: Vec<Zeroizing<String>>,
    cursor: Option<usize>,
    draft: Option<Zeroizing<String>>,
}

impl FindHistory {
    fn field(&mut self, replacement: bool) -> &mut Field {
        if replacement {
            &mut self.replacement
        } else {
            &mut self.query
        }
    }

    pub(crate) fn remember(&mut self, replacement: bool, value: &str) {
        let field = self.field(replacement);
        field.cursor = None;
        field.draft = None;
        if value.is_empty()
            || value.len() > MAX_ENTRY_BYTES
            || field.entries.last().is_some_and(|s| s.as_str() == value)
        {
            return;
        }
        let entry = if let Some(i) = field.entries.iter().position(|s| s.as_str() == value) {
            field.entries.remove(i)
        } else {
            if field.entries.len() == LIMIT {
                field.entries.remove(0);
            }
            Zeroizing::new(value.to_owned())
        };
        field.entries.push(entry);
    }

    pub(crate) fn remember_both(&mut self, query: &str, replacement: &str) {
        self.remember(false, query);
        self.remember(true, replacement);
    }

    /// The caller can select the entire recalled value, including at the
    /// boundaries. Returning None means this field has no history at all.
    pub(crate) fn recall(&mut self, replacement: bool, up: bool, current: &str) -> Option<String> {
        let field = self.field(replacement);
        if current.len() > MAX_ENTRY_BYTES {
            return None;
        }
        let last = field.entries.len().checked_sub(1)?;
        // A manual edit starts a new traversal, independently of the other
        // field. Recalling a value itself may also cause an input notification.
        if field
            .cursor
            .is_some_and(|i| field.entries[i].as_str() != current)
        {
            field.cursor = None;
            field.draft = None;
        }
        let index = match field.cursor {
            None if !up => return Some(current.to_owned()),
            None => {
                field.draft = Some(Zeroizing::new(current.to_owned()));
                last
            }
            Some(i) if up => i.saturating_sub(1),
            Some(i) if i < last => i + 1,
            Some(_) => {
                field.cursor = None;
                return field.draft.take().map(|text| text.as_str().to_owned());
            }
        };
        field.cursor = Some(index);
        Some(field.entries[index].as_str().to_owned())
    }

    /// Drop and wipe all retained values when the owning panel is destroyed
    /// or the editor transitions to a locked state.
    #[cfg(test)]
    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_drafts_cannot_be_retained_or_displaced() {
        let mut h = FindHistory::default();
        let huge = "ф".repeat(MAX_ENTRY_BYTES);
        h.remember(true, "small");
        h.remember(true, &huge);
        assert_eq!(h.recall(true, true, &huge), None);
        assert_eq!(h.recall(true, true, "").as_deref(), Some("small"));
    }

    #[test]
    fn search_and_replace_restore_their_own_drafts_at_both_limits() {
        let mut h = FindHistory::default();
        assert_eq!(h.recall(false, true, "draft"), None);
        h.remember_both("слово", "одно");
        h.remember_both("词", "два");
        assert_eq!(h.recall(false, false, "draft").as_deref(), Some("draft"));
        assert_eq!(h.recall(false, true, "draft").as_deref(), Some("词"));
        assert_eq!(h.recall(true, true, "").as_deref(), Some("два"));
        assert_eq!(h.recall(false, true, "词").as_deref(), Some("слово"));
        assert_eq!(h.recall(false, true, "слово").as_deref(), Some("слово"));
        assert_eq!(h.recall(true, false, "два").as_deref(), Some(""));
        assert_eq!(h.recall(false, false, "слово").as_deref(), Some("词"));
        assert_eq!(h.recall(false, false, "词").as_deref(), Some("draft"));
    }

    #[test]
    fn deduplicates_exact_values_and_skips_empty_but_not_whitespace() {
        let mut h = FindHistory::default();
        for entry in ["x", "X", " ", "x", "x", ""] {
            h.remember(true, entry);
        }
        assert_eq!(h.replacement.entries.len(), 3);
        assert_eq!(h.recall(false, true, "x"), None);
        assert_eq!(h.recall(true, true, "").as_deref(), Some("x"));
        assert_eq!(h.recall(true, true, "x").as_deref(), Some(" "));
        assert_eq!(h.recall(true, true, " ").as_deref(), Some("X"));
    }

    #[test]
    fn reusing_an_old_entry_keeps_it_before_evicting_the_next_oldest() {
        let mut h = FindHistory::default();
        for i in 0..20 {
            h.remember(false, &i.to_string());
        }
        h.remember(false, "0");
        h.remember(false, "20");
        assert_eq!(h.query.entries.len(), 20);
        assert_eq!(h.query.entries[0].as_str(), "2");
        assert_eq!(h.recall(false, true, "").as_deref(), Some("20"));
        assert_eq!(h.recall(false, true, "20").as_deref(), Some("0"));
    }

    #[test]
    fn edits_restart_navigation_and_lock_forgets_both_values_and_drafts() {
        let mut h = FindHistory::default();
        h.remember_both("old", "abc");
        h.remember_both("recent", "$1");
        assert_eq!(h.recall(false, true, "draft").as_deref(), Some("recent"));
        assert_eq!(h.recall(false, true, "edited").as_deref(), Some("recent"));
        assert_eq!(h.recall(false, false, "recent").as_deref(), Some("edited"));
        assert_eq!(h.recall(false, true, "change").as_deref(), Some("recent"));
        assert_eq!(h.recall(true, true, "change").as_deref(), Some("$1"));
        h.remember(false, "recent");
        assert_eq!(h.recall(false, false, "recent").as_deref(), Some("recent"));
        assert_eq!(h.recall(true, false, "$1").as_deref(), Some("change"));
        h.recall(false, true, "changed");
        h.recall(true, true, "changed");
        h.clear();
        assert!(h.query.draft.is_none() && h.replacement.draft.is_none());
        assert_eq!(h.recall(false, true, ""), None);
        assert_eq!(h.recall(true, true, ""), None);
    }
}
