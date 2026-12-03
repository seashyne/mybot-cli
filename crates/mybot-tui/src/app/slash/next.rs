use super::super::{App, Ctx, Entry};
use crate::backlog::BacklogStore;
use crate::suggest::{self, Suggestion};

impl App {
    pub(super) fn next_command(&mut self, args: &str, ctx: &Ctx) {
        let action = args.trim().to_ascii_lowercase();

        match action.as_str() {
            "" | "list" => {
                let mut text = suggest::render(&self.suggestions);
                if !self.suggestions.is_empty() {
                    text.push_str(usage());
                }
                self.transcript.push(Entry::Info(text));
            }
            "all" => {
                let items = self.suggestions.clone();
                if items.is_empty() {
                    self.info("no suggestions to add");
                    return;
                }
                self.add_to_backlog(items, ctx);
            }
            "clear" | "dismiss" | "drop" => {
                if self.suggestions.is_empty() {
                    self.info("no suggestions to clear");
                    return;
                }
                self.suggestions.clear();
                let agent = ctx.agent.clone();
                tokio::spawn(async move {
                    agent.lock().await.set_suggestions(Vec::new()).await;
                });
                self.info("cleared next-step suggestions");
            }
            other => match other.parse::<usize>() {
                Ok(index) if index >= 1 && index <= self.suggestions.len() => {
                    let item = self.suggestions[index - 1].clone();
                    self.add_to_backlog(vec![item], ctx);
                }
                _ => self.info(format!("unknown /next action '{other}'\n{}", usage())),
            },
        }
    }

    fn add_to_backlog(&mut self, items: Vec<Suggestion>, ctx: &Ctx) {
        let mut store = BacklogStore::load(&self.cwd);
        let mut added = Vec::new();
        for item in &items {
            match store.add(&item.title, &item.priority) {
                Ok(entry) => added.push(entry.id),
                Err(error) => {
                    self.info(error);
                    return;
                }
            }
        }
        if let Err(error) = store.save() {
            self.info(format!("cannot save backlog: {error}"));
            return;
        }

        self.backlog = store.items.clone();
        self.suggestions
            .retain(|left| !items.iter().any(|item| item.title == left.title));
        let remaining = self.suggestions.clone();
        let agent = ctx.agent.clone();
        tokio::spawn(async move {
            agent.lock().await.set_suggestions(remaining).await;
        });
        self.refresh_system(ctx);
        self.info(format!(
            "added {} task(s) to the backlog: {}",
            added.len(),
            added.join(", ")
        ));
    }
}

fn usage() -> &'static str {
    "  /next          list suggested next steps\n  /next all      add every suggestion to the backlog\n  /next <n>      add suggestion n\n  /next clear    dismiss the suggestions"
}
