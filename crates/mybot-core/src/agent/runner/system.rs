//! Session hand-off state: the todo list and the follow-up suggestions, plus
//! the live system-prompt sections derived from them.

use std::sync::Arc;

use tokio::sync::Mutex;

use crate::protocol::Message;
use crate::session::Session;
use crate::suggest::Suggestion;
use crate::tools::TodoItem;

use super::Agent;

impl Agent {
    /// Clear the conversation and optionally switch to a new session ledger.
    pub async fn reset(&mut self, session: Option<Arc<Mutex<Session>>>) {
        self.reset_with(session, Vec::new()).await;
    }

    /// Replace the conversation with a loaded session's history, todos, and
    /// suggestions.
    pub async fn reset_with(
        &mut self,
        session: Option<Arc<Mutex<Session>>>,
        messages: Vec<Message>,
    ) {
        let (todos, suggestions) = match &session {
            Some(session) => {
                let session = session.lock().await;
                (session.todos.clone(), session.suggestions.clone())
            }
            None => (Vec::new(), Vec::new()),
        };
        self.messages = messages;
        self.session = session;
        *self.todos.lock().await = todos.clone();
        *self.suggestions.lock().await = suggestions.clone();
        self.set_todos_system(&todos);
        self.set_suggestions_system(&suggestions);
    }

    /// Keep a `<todos>` system section in sync with the live todo list, so a
    /// resumed or compacted session still knows which item is in progress.
    pub(super) fn set_todos_system(&mut self, todos: &[TodoItem]) {
        self.system
            .retain(|part| !part.trim_start().starts_with("<todos>"));
        if todos.is_empty() {
            return;
        }
        let mut block = String::from(
            "<todos>\nCurrent session todo list, restored from the ledger. Continue from the in-progress item and update the list with `todowrite`.\n",
        );
        for todo in todos {
            let marker = match todo.status.as_str() {
                "completed" => "x",
                "in_progress" => "~",
                _ => " ",
            };
            block.push_str(&format!(
                "- [{marker}] {} ({})\n",
                todo.content, todo.priority
            ));
        }
        block.push_str("</todos>");
        self.system.push(block);
    }

    /// Keep a `<suggestions>` system section in sync with the live list, so a
    /// resumed session still knows which follow-ups were proposed.
    pub(super) fn set_suggestions_system(&mut self, items: &[Suggestion]) {
        self.system
            .retain(|part| !part.trim_start().starts_with("<suggestions>"));
        if let Some(block) = crate::suggest::prompt_block(items) {
            self.system.push(block);
        }
    }
}
