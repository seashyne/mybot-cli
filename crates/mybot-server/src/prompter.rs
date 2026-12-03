use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use tokio::sync::{Mutex, mpsc, oneshot};
use uuid::Uuid;

use mybot_core::permissions::{Decision, PermissionRequest, Prompter};

use crate::wire::ServerEvent;

/// How long a turn waits for a client to answer an approval before denying.
const APPROVAL_TIMEOUT: Duration = Duration::from_secs(300);

/// Approval answers arriving over HTTP, shared with the router so
/// `POST /api/approvals/:id` can resolve a prompt that is blocking the agent.
pub type Pending = Arc<Mutex<HashMap<String, oneshot::Sender<Decision>>>>;

/// Routes approval prompts to the SSE stream of the turn that is running.
///
/// One prompter belongs to one session, because a session runs at most one
/// turn at a time. `bind`/`unbind` bracket the turn so an answer from an old
/// stream cannot resolve a prompt raised by the next one.
pub struct HttpPrompter {
    sink: Mutex<Option<mpsc::Sender<ServerEvent>>>,
    pending: Pending,
    mine: Mutex<Vec<String>>,
}

impl HttpPrompter {
    pub fn new(pending: Pending) -> Self {
        Self {
            sink: Mutex::new(None),
            pending,
            mine: Mutex::new(Vec::new()),
        }
    }

    pub async fn bind(&self, tx: mpsc::Sender<ServerEvent>) {
        *self.sink.lock().await = Some(tx);
    }

    /// Detaches from the finished turn and drops any prompt it left pending.
    pub async fn unbind(&self) {
        *self.sink.lock().await = None;
        let ids = std::mem::take(&mut *self.mine.lock().await);
        let mut pending = self.pending.lock().await;
        for id in ids {
            pending.remove(&id);
        }
    }
}

#[async_trait]
impl Prompter for HttpPrompter {
    async fn ask(&self, request: &PermissionRequest) -> Decision {
        let id = Uuid::new_v4().to_string();
        let (reply, response) = oneshot::channel();
        self.pending.lock().await.insert(id.clone(), reply);
        self.mine.lock().await.push(id.clone());

        let sink = self.sink.lock().await.clone();
        let Some(sink) = sink else {
            self.forget(&id).await;
            return Decision::Deny;
        };
        let event = ServerEvent::Approval {
            id: id.clone(),
            request: request.clone(),
        };
        if sink.send(event).await.is_err() {
            self.forget(&id).await;
            return Decision::Deny;
        }

        match tokio::time::timeout(APPROVAL_TIMEOUT, response).await {
            Ok(Ok(decision)) => decision,
            _ => {
                self.forget(&id).await;
                Decision::Deny
            }
        }
    }
}

impl HttpPrompter {
    async fn forget(&self, id: &str) {
        self.pending.lock().await.remove(id);
        self.mine.lock().await.retain(|item| item != id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> PermissionRequest {
        PermissionRequest {
            tool: "bash".into(),
            summary: "run cargo test".into(),
            detail: "cargo test".into(),
            always_rule: None,
            scope: mybot_core::permissions::RequestScope::General,
        }
    }

    #[tokio::test]
    async fn answers_route_back_to_the_waiting_turn() {
        let pending: Pending = Arc::new(Mutex::new(HashMap::new()));
        let prompter = Arc::new(HttpPrompter::new(pending.clone()));
        let (tx, mut rx) = mpsc::channel(8);
        prompter.bind(tx).await;

        let waiting = {
            let prompter = prompter.clone();
            tokio::spawn(async move { prompter.ask(&request()).await })
        };

        let ServerEvent::Approval { id, .. } = rx.recv().await.unwrap() else {
            panic!("expected an approval event");
        };
        assert!(pending.lock().await.contains_key(&id));
        // Mirrors what `POST /api/approvals/{id}` does.
        let reply = pending.lock().await.remove(&id).unwrap();
        reply.send(Decision::AllowOnce).unwrap();
        assert_eq!(waiting.await.unwrap(), Decision::AllowOnce);
        assert!(!pending.lock().await.contains_key(&id));
    }

    #[tokio::test]
    async fn unbind_drops_pending_prompts_and_denies() {
        let pending: Pending = Arc::new(Mutex::new(HashMap::new()));
        let prompter = Arc::new(HttpPrompter::new(pending.clone()));
        let (tx, mut rx) = mpsc::channel(8);
        prompter.bind(tx).await;

        let waiting = {
            let prompter = prompter.clone();
            tokio::spawn(async move { prompter.ask(&request()).await })
        };
        let _ = rx.recv().await.unwrap();
        prompter.unbind().await;

        assert_eq!(waiting.await.unwrap(), Decision::Deny);
        assert!(pending.lock().await.is_empty());
    }
}
