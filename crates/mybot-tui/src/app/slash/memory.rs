use super::super::{App, Ctx, Entry};
use crate::memory::{MemoryKind, MemoryStore};

impl App {
    pub(super) fn memory_command(&mut self, args: &str, ctx: &Ctx) {
        let (global, args) = global_flag(args);
        let mut store = if global {
            MemoryStore::load_global()
        } else {
            MemoryStore::load(&self.cwd)
        };
        let args = args.trim();

        if args.is_empty() {
            let mut text = store.render_index();
            text.push_str(&format!(
                "\nscope: {}\nroot: {}\n/remember <text> saves a note · /memory delete <name> removes one",
                if global { "global" } else { "project" },
                store.root.display()
            ));
            self.transcript.push(Entry::Info(text));
            return;
        }

        if let Some(name) = args
            .strip_prefix("delete ")
            .or_else(|| args.strip_prefix("forget "))
        {
            let name = name.trim();
            match store.delete(name) {
                Ok(true) => {
                    self.refresh_system(ctx);
                    self.info(format!("deleted memory '{}'", crate::memory::slugify(name)));
                }
                Ok(false) => self.info(format!("unknown memory '{name}'")),
                Err(error) => self.info(format!("cannot delete memory: {error}")),
            }
            return;
        }

        let name = args.strip_prefix("show ").unwrap_or(args).trim();
        match store.get(name) {
            Some(entry) => self.transcript.push(Entry::Info(format!(
                "# {} ({})\n{}\n\n{}",
                entry.title,
                entry.kind.as_str(),
                entry.description,
                entry.body
            ))),
            None => self.info(format!("unknown memory '{name}' (try /memory)")),
        }
    }

    pub(super) fn remember_command(&mut self, args: &str, ctx: &Ctx) {
        let (global, args) = global_flag(args);
        if args.trim().is_empty() {
            self.info("usage: /remember [--global] <text>");
            return;
        }
        let mut store = if global {
            MemoryStore::load_global()
        } else {
            MemoryStore::load(&self.cwd)
        };
        let args = args.trim();
        let title: String = args
            .lines()
            .next()
            .unwrap_or(args)
            .chars()
            .take(60)
            .collect();
        let name = format!("note-{}", chrono::Local::now().format("%Y%m%d-%H%M%S"));
        let kind = if global {
            MemoryKind::User
        } else {
            MemoryKind::Project
        };
        match store.write(&name, &title, &title, kind, args) {
            Ok(path) => {
                self.refresh_system(ctx);
                self.info(format!("saved memory to {}", path.display()));
                self.transcript.push(Entry::Info(format!(
                    "memory saved: {}",
                    crate::memory::slugify(&name)
                )));
            }
            Err(error) => self.info(format!("cannot save memory: {error}")),
        }
    }
}

/// Pull `--global`/`-g` out of a command's arguments.
fn global_flag(args: &str) -> (bool, String) {
    let mut global = false;
    let mut rest = Vec::new();
    for part in args.split_whitespace() {
        if part == "--global" || part == "-g" {
            global = true;
        } else {
            rest.push(part);
        }
    }
    (global, rest.join(" "))
}
