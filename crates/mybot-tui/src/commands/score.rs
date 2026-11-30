use super::CommandSpec;

pub(super) fn score(query: &str, command: &CommandSpec) -> Option<i32> {
    if query.is_empty() {
        return Some(0);
    }
    let query = query.to_ascii_lowercase();
    let name = command.name.to_ascii_lowercase();

    if name == query {
        return Some(1000);
    }
    if name.starts_with(&query) {
        return Some(900 - name.len() as i32);
    }
    for alias in command.aliases {
        let alias = alias.to_ascii_lowercase();
        if alias == query {
            return Some(850);
        }
        if alias.starts_with(&query) {
            return Some(800 - alias.len() as i32);
        }
    }
    if name.contains(&query) {
        return Some(700 - name.len() as i32);
    }
    if is_subsequence(&query, &name) {
        return Some(500 - name.len() as i32);
    }
    if command.description.to_ascii_lowercase().contains(&query) {
        return Some(300);
    }
    None
}

fn is_subsequence(query: &str, text: &str) -> bool {
    let mut chars = text.chars();
    query
        .chars()
        .all(|wanted| chars.any(|candidate| candidate == wanted))
}
