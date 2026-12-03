use std::path::PathBuf;

use ratatui::Terminal;
use ratatui::backend::TestBackend;

use super::draw;
use crate::app::{App, Status};
use crate::config::PermissionMode;
use crate::suggest::Suggestion;

fn app() -> App {
    App::new(
        Status {
            provider: "mock".into(),
            model: "mock-model".into(),
            permission: PermissionMode::Auto,
            thinking_budget: None,
            session: "abc12345".into(),
            input_tokens: 0,
            output_tokens: 0,
            total_input_tokens: 0,
            total_output_tokens: 0,
        },
        PathBuf::from("/tmp"),
        None,
    )
}

#[test]
fn draws_the_next_steps_panel() {
    let mut app = app();
    app.suggestions = vec![Suggestion {
        title: "Add parser tests".into(),
        why: "no coverage".into(),
        priority: "high".into(),
    }];

    let backend = TestBackend::new(90, 30);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal.draw(|frame| draw(frame, &mut app)).unwrap();

    let text: String = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect::<Vec<_>>()
        .join("");
    assert!(text.contains("next · /next all"), "buffer: {text:?}");
    assert!(text.contains("Add parser tests"), "buffer: {text:?}");
    assert!(text.contains("no coverage"), "buffer: {text:?}");
}

#[test]
fn hides_the_next_steps_panel_when_empty() {
    let mut app = app();
    let backend = TestBackend::new(90, 30);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal.draw(|frame| draw(frame, &mut app)).unwrap();

    let text: String = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect::<Vec<_>>()
        .join("");
    assert!(!text.contains("next · /next all"), "buffer: {text:?}");
}
