//! Follow-up tasks the agent proposes after it finishes a piece of work.
//!
//! Suggestions are per-session and short-lived, unlike the durable backlog:
//! the agent calls the `suggest` tool, the list is shown in the TUI/desktop and
//! stored in the session ledger, and the user can promote any of them into the
//! backlog with `/next`.

use serde::{Deserialize, Serialize};

pub const MAX_ITEMS: usize = 3;
const MAX_TITLE_CHARS: usize = 120;
const MAX_WHY_CHARS: usize = 240;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Suggestion {
    pub title: String,
    #[serde(default)]
    pub why: String,
    #[serde(default = "default_priority")]
    pub priority: String,
}

fn default_priority() -> String {
    "medium".into()
}

/// Trim, drop empty titles, dedupe by title, normalise priority, and cap the
/// list so a chatty model cannot flood the panel.
pub fn normalize(items: Vec<Suggestion>) -> Vec<Suggestion> {
    let mut out: Vec<Suggestion> = Vec::new();
    for item in items {
        let title = cap_chars(item.title.trim(), MAX_TITLE_CHARS);
        if title.is_empty() {
            continue;
        }
        if out
            .iter()
            .any(|existing| existing.title.eq_ignore_ascii_case(&title))
        {
            continue;
        }
        out.push(Suggestion {
            title,
            why: cap_chars(item.why.trim(), MAX_WHY_CHARS),
            priority: crate::backlog::normalize_priority(&item.priority),
        });
        if out.len() == MAX_ITEMS {
            break;
        }
    }
    out
}

/// System-prompt section listing what the agent just proposed.
pub fn prompt_block(items: &[Suggestion]) -> Option<String> {
    if items.is_empty() {
        return None;
    }
    let mut block = String::from(
        "<suggestions>\nNext steps you proposed after the last piece of work. They are not tasks yet; the user can add them to the project backlog with `/next`.\n",
    );
    for (index, item) in items.iter().enumerate() {
        block.push_str(&format!(
            "{}. {} ({})",
            index + 1,
            item.title,
            item.priority
        ));
        if !item.why.is_empty() {
            block.push_str(&format!(" — {}", item.why));
        }
        block.push('\n');
    }
    block.push_str("</suggestions>");
    Some(block)
}

/// Human-readable list used by the `/next` command.
pub fn render(items: &[Suggestion]) -> String {
    if items.is_empty() {
        return "no next-step suggestions".to_string();
    }
    let mut text = String::from("next steps · /next all adds every item · /next 1 adds one\n");
    for (index, item) in items.iter().enumerate() {
        text.push_str(&format!(
            "{}. {} ({})\n",
            index + 1,
            item.title,
            item.priority
        ));
        if !item.why.is_empty() {
            text.push_str(&format!("   {}\n", item.why));
        }
    }
    text
}

fn cap_chars(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_string();
    }
    let mut out: String = text.chars().take(limit.saturating_sub(1)).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(title: &str, why: &str, priority: &str) -> Suggestion {
        Suggestion {
            title: title.into(),
            why: why.into(),
            priority: priority.into(),
        }
    }

    #[test]
    fn normalize_drops_empty_and_caps_the_list() {
        let items = normalize(vec![
            item("  ", "nothing", "high"),
            item("one", "", ""),
            item("two", "", ""),
            item("three", "", ""),
            item("four", "", ""),
        ]);
        assert_eq!(items.len(), MAX_ITEMS);
        assert_eq!(items[0].title, "one");
        assert_eq!(items[0].priority, "medium");
    }

    #[test]
    fn normalize_dedupes_case_insensitively() {
        let items = normalize(vec![item("Ship it", "", ""), item("ship it", "", "")]);
        assert_eq!(items.len(), 1);
    }

    #[test]
    fn prompt_block_is_none_when_empty() {
        assert!(prompt_block(&[]).is_none());
        let block = prompt_block(&[item("Add tests", "no coverage", "high")]).unwrap();
        assert!(block.starts_with("<suggestions>"));
        assert!(block.contains("1. Add tests (high) — no coverage"));
    }

    #[test]
    fn render_numbers_every_item() {
        let text = render(&[item("a", "", "low"), item("b", "why b", "high")]);
        assert!(text.contains("1. a (low)"));
        assert!(text.contains("2. b (high)"));
        assert!(text.contains("why b"));
    }
}
