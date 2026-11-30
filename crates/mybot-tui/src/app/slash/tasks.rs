use super::super::{App, Ctx, Entry};
use crate::backlog::BacklogStore;

impl App {
    pub(super) fn tasks_command(&mut self, args: &str, ctx: &Ctx) {
        let (verb, rest) = args.split_once(' ').unwrap_or((args, ""));
        let verb = verb.trim().to_ascii_lowercase();
        let rest = rest.trim();

        match verb.as_str() {
            "" | "list" => {
                let store = BacklogStore::load(&self.cwd);
                self.transcript.push(Entry::Info(store.render(false)));
            }
            "all" => {
                let store = BacklogStore::load(&self.cwd);
                self.transcript.push(Entry::Info(store.render(true)));
            }
            "add" => {
                let (priority, text) = split_priority(rest);
                if text.is_empty() {
                    self.info("usage: /tasks add [high|low] <text>");
                    return;
                }
                let mut store = BacklogStore::load(&self.cwd);
                match store.add(text, priority) {
                    Ok(item) => self.save_backlog(
                        store,
                        ctx,
                        format!("added [{}] {}", item.id, item.content),
                    ),
                    Err(error) => self.info(error),
                }
            }
            "start" | "doing" | "progress" => {
                self.update_status(ctx, rest, "in_progress", "started")
            }
            "done" | "complete" | "completed" => {
                self.update_status(ctx, rest, "completed", "completed")
            }
            "reopen" | "pending" => self.update_status(ctx, rest, "pending", "reopened"),
            "rm" | "remove" | "delete" | "del" => {
                if rest.is_empty() {
                    self.info("usage: /tasks rm <id>");
                    return;
                }
                let mut store = BacklogStore::load(&self.cwd);
                if store.remove(rest) {
                    self.save_backlog(store, ctx, format!("removed [{rest}]"));
                } else {
                    self.info(format!("unknown task '{rest}'"));
                }
            }
            "clear" => {
                let mut store = BacklogStore::load(&self.cwd);
                let removed = store.clear_completed();
                if removed == 0 {
                    self.info("no completed tasks to clear");
                } else {
                    self.save_backlog(store, ctx, format!("cleared {removed} completed task(s)"));
                }
            }
            other => self.info(format!("unknown /tasks action '{other}'\n{}", usage())),
        }
    }

    fn update_status(&mut self, ctx: &Ctx, id: &str, status: &str, verb: &str) {
        if id.is_empty() {
            self.info(format!("usage: /tasks {verb} <id>"));
            return;
        }
        let mut store = BacklogStore::load(&self.cwd);
        match store.update(id, Some(status), None, None) {
            Ok(item) => {
                self.save_backlog(store, ctx, format!("{verb} [{}] {}", item.id, item.content))
            }
            Err(error) => self.info(error),
        }
    }

    fn save_backlog(&mut self, store: BacklogStore, ctx: &Ctx, message: String) {
        match store.save() {
            Ok(()) => {
                self.backlog = store.items.clone();
                self.refresh_system(ctx);
                self.info(message);
            }
            Err(error) => self.info(format!("cannot save backlog: {error}")),
        }
    }
}

fn split_priority(text: &str) -> (&str, &str) {
    if let Some((first, rest)) = text.split_once(' ')
        && matches!(
            first.to_ascii_lowercase().as_str(),
            "high" | "medium" | "low" | "urgent" | "later"
        )
        && !rest.trim().is_empty()
    {
        return (first, rest.trim());
    }
    ("medium", text.trim())
}

fn usage() -> &'static str {
    "  /tasks                 list open tasks\n  /tasks all             include completed\n  /tasks add [high|low] <text>\n  /tasks start <id>      mark in progress\n  /tasks done <id>       mark completed\n  /tasks reopen <id>     back to pending\n  /tasks rm <id>         delete a task\n  /tasks clear           drop completed tasks"
}
