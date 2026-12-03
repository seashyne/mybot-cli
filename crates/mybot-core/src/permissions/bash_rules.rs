//! Command risk classification for the `bash` tool.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BashRisk {
    /// Read-only command that is safe to auto-approve.
    Safe,
    /// Unknown side effects; ask the user unless a rule allows it.
    Risky,
    /// Destructive command that is denied in every mode.
    Dangerous,
}

const DANGEROUS: &[&str] = &[
    "rm -rf /",
    "rm -rf ~",
    "rm -rf $home",
    "rm -fr /",
    "mkfs.",
    "dd if=",
    ":(){",
    "chmod -r 777 /",
    "chown -r ",
    "> /dev/sd",
    "shutdown",
    "reboot",
    "halt",
];

pub fn classify(command: &str) -> BashRisk {
    let lowered = command.to_ascii_lowercase().replace("  ", " ");

    for pattern in DANGEROUS {
        if lowered.contains(pattern) {
            // `dd if=` is only dangerous when it writes to a device.
            if *pattern == "dd if=" && !lowered.contains("of=/dev/") {
                continue;
            }
            return BashRisk::Dangerous;
        }
    }

    // Any redirection may write to disk.
    if command.contains('>') || command.contains("<<") {
        return BashRisk::Risky;
    }

    let segments = split_segments(command);
    if segments.is_empty() {
        return BashRisk::Risky;
    }

    let mut all_safe = true;
    for segment in segments {
        let segment = segment.trim();
        if segment.is_empty() {
            continue;
        }
        let Some(program) = segment.split_whitespace().next() else {
            continue;
        };
        let program = program.rsplit('/').next().unwrap_or(program);
        let subcommand_ok = match program {
            "git" => is_safe_git(segment),
            "cargo" => is_safe_cargo(segment),
            _ => true,
        };
        if !is_safe_program(program) || !subcommand_ok {
            all_safe = false;
            break;
        }
    }

    if all_safe {
        BashRisk::Safe
    } else {
        BashRisk::Risky
    }
}

fn split_segments(command: &str) -> Vec<&str> {
    let mut segments = vec![command];
    for separator in ["&&", "||", ";", "|", "\n"] {
        segments = segments
            .into_iter()
            .flat_map(|part| part.split(separator))
            .collect();
    }
    segments
}

fn is_safe_program(program: &str) -> bool {
    matches!(
        program,
        "ls" | "cat"
            | "head"
            | "tail"
            | "wc"
            | "pwd"
            | "echo"
            | "printf"
            | "which"
            | "whoami"
            | "date"
            | "uname"
            | "find"
            | "rg"
            | "grep"
            | "fd"
            | "sort"
            | "uniq"
            | "cut"
            | "tr"
            | "diff"
            | "stat"
            | "file"
            | "du"
            | "df"
            | "tree"
            | "bat"
            | "jq"
            | "git"
            | "cargo"
    )
}

fn is_safe_git(segment: &str) -> bool {
    let mut words = segment.split_whitespace();
    let _ = words.next();
    let Some(subcommand) = words.next() else {
        return false;
    };
    matches!(
        subcommand,
        "status"
            | "diff"
            | "log"
            | "show"
            | "branch"
            | "remote"
            | "rev-parse"
            | "describe"
            | "blame"
            | "ls-files"
            | "ls-tree"
            | "shortlog"
            | "tag"
    ) && !segment.contains(" -d ")
        && !segment.contains(" -D ")
        && !segment.contains(" --delete")
}

fn is_safe_cargo(segment: &str) -> bool {
    let mut words = segment.split_whitespace();
    let _ = words.next();
    let Some(subcommand) = words.next() else {
        return false;
    };
    matches!(
        subcommand,
        "check" | "build" | "clippy" | "fmt" | "metadata" | "tree" | "--version" | "locate-project"
    )
}

/// A `git` invocation that changes repository state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitWrite {
    /// The command segment, for the error message.
    pub segment: String,
    pub subcommand: String,
}

/// Find the first `git` call that writes to the repository or its index.
///
/// Used to stop a teammate from rewriting the lead's checkout through `bash`;
/// read-only subcommands such as `status`, `diff`, and `log` are ignored.
pub fn mutating_git(command: &str) -> Option<GitWrite> {
    mutating_git_inner(command, 0)
}

fn mutating_git_inner(command: &str, depth: usize) -> Option<GitWrite> {
    if depth > 4 {
        return None;
    }
    for segment in split_segments(command) {
        let words: Vec<&str> = segment.split_whitespace().collect();
        let mut index = 0;
        while index < words.len() && words[index].contains('=') {
            index += 1;
        }
        let Some(program) = words.get(index) else {
            continue;
        };
        let program = program.rsplit('/').next().unwrap_or(program);
        if matches!(program, "bash" | "sh" | "zsh" | "dash")
            && let Some(position) = words.iter().position(|word| *word == "-c")
        {
            let inner = words[position + 1..].join(" ").replace(['\'', '"'], "");
            if let Some(found) = mutating_git_inner(&inner, depth + 1) {
                return Some(found);
            }
        }
        if program != "git" {
            continue;
        }
        index += 1;
        while index < words.len() {
            match words[index] {
                "-C" | "-c" | "--git-dir" | "--work-tree" => index += 2,
                flag if flag.starts_with('-') => index += 1,
                _ => break,
            }
        }
        let Some(subcommand) = words.get(index) else {
            continue;
        };
        let args = &words[index + 1..];
        if writes_git(subcommand, args) {
            return Some(GitWrite {
                segment: segment.trim().to_string(),
                subcommand: subcommand.to_string(),
            });
        }
    }
    None
}

fn writes_git(subcommand: &str, args: &[&str]) -> bool {
    match subcommand {
        "add" | "commit" | "reset" | "checkout" | "restore" | "clean" | "rebase" | "merge"
        | "cherry-pick" | "revert" | "stash" | "am" | "apply" | "switch" | "pull" | "push"
        | "update-ref" | "gc" | "prune" | "worktree" => true,
        "branch" => has_any(args, &["-d", "-D", "-m", "-M", "-f", "--delete", "--move", "--force"]),
        "tag" => has_any(args, &["-d", "-a", "-f", "--delete", "--force"]),
        "remote" => has_any(args, &["add", "remove", "rename", "set-url", "set-head"]),
        "config" => !has_any(args, &["--get", "--get-all", "--list", "-l", "--show-origin"]),
        _ => false,
    }
}

fn has_any(args: &[&str], needles: &[&str]) -> bool {
    args.iter().any(|arg| needles.contains(arg))
}

/// Commands with no writes, no network, and no long-running side effects.
/// Teammates run these without taking the shell lease.
pub fn is_read_only(command: &str) -> bool {
    if command.contains('>') || command.contains("<<") {
        return false;
    }
    let segments = split_segments(command);
    if segments.is_empty() {
        return false;
    }
    segments.iter().all(|segment| {
        let words: Vec<&str> = segment.split_whitespace().collect();
        let mut index = 0;
        while index < words.len() && words[index].contains('=') {
            index += 1;
        }
        let Some(program) = words.get(index) else {
            return true;
        };
        let program = program.rsplit('/').next().unwrap_or(program);
        match program {
            "git" => words.get(index + 1).is_some_and(|sub| {
                matches!(
                    *sub,
                    "status"
                        | "diff"
                        | "log"
                        | "show"
                        | "branch"
                        | "remote"
                        | "rev-parse"
                        | "describe"
                        | "blame"
                        | "ls-files"
                        | "ls-tree"
                        | "shortlog"
                        | "tag"
                ) && !writes_git(sub, &words[index + 2..])
            }),
            "cargo" => words.get(index + 1).is_some_and(|sub| {
                matches!(
                    *sub,
                    "metadata" | "tree" | "--version" | "locate-project"
                )
            }),
            _ => matches!(
                program,
                "ls" | "cat"
                    | "head"
                    | "tail"
                    | "wc"
                    | "pwd"
                    | "echo"
                    | "printf"
                    | "which"
                    | "whoami"
                    | "date"
                    | "uname"
                    | "find"
                    | "rg"
                    | "grep"
                    | "fd"
                    | "sort"
                    | "uniq"
                    | "cut"
                    | "tr"
                    | "diff"
                    | "stat"
                    | "file"
                    | "du"
                    | "df"
                    | "tree"
                    | "bat"
                    | "jq"
            ),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_only_commands_are_safe() {
        assert_eq!(classify("ls -la"), BashRisk::Safe);
        assert_eq!(classify("git status"), BashRisk::Safe);
        assert_eq!(classify("grep -r foo . | head -20"), BashRisk::Safe);
        assert_eq!(classify("cargo check && cargo build"), BashRisk::Safe);
    }

    #[test]
    fn unknown_commands_are_risky() {
        assert_eq!(classify("npm install"), BashRisk::Risky);
        assert_eq!(classify("python script.py"), BashRisk::Risky);
        assert_eq!(classify("echo hi > out.txt"), BashRisk::Risky);
        assert_eq!(classify("git push"), BashRisk::Risky);
    }

    #[test]
    fn destructive_commands_are_dangerous() {
        assert_eq!(classify("rm -rf /"), BashRisk::Dangerous);
        assert_eq!(classify("rm -rf ~"), BashRisk::Dangerous);
        assert_eq!(classify("mkfs.ext4 /dev/sda1"), BashRisk::Dangerous);
        assert_eq!(classify("dd if=/dev/zero of=/dev/sda"), BashRisk::Dangerous);
    }

    #[test]
    fn safe_dd_without_device_is_not_dangerous() {
        assert_ne!(classify("dd if=a.img of=b.img"), BashRisk::Dangerous);
    }

    #[test]
    fn finds_git_calls_that_write() {
        assert_eq!(
            mutating_git("cargo test && git reset --hard").unwrap().subcommand,
            "reset"
        );
        assert_eq!(
            mutating_git("git -C /tmp/repo commit -m x").unwrap().subcommand,
            "commit"
        );
        assert_eq!(mutating_git("git push origin HEAD").unwrap().subcommand, "push");
        assert_eq!(mutating_git("git branch -D topic").unwrap().subcommand, "branch");
        assert!(mutating_git("git status && git diff --stat").is_none());
        assert!(mutating_git("git branch -a").is_none());
        assert!(mutating_git("rg 'git reset' src").is_none());
        assert_eq!(
            mutating_git("bash -c 'git reset --hard'").unwrap().subcommand,
            "reset"
        );
    }

    #[test]
    fn read_only_commands_are_recognised() {
        assert!(is_read_only("ls -la && git status"));
        assert!(is_read_only("rg foo src | head"));
        assert!(!is_read_only("cargo build"));
        assert!(!is_read_only("npm install"));
        assert!(!is_read_only("echo hi > out.txt"));
    }
}
