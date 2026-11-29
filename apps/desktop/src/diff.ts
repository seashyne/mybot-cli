/// Helpers for the `--- / +++ / @@ / - / +` previews produced by
/// `tools::diff::preview` in the core.

export type DiffLine = {
  kind: "meta" | "hunk" | "add" | "del" | "note";
  text: string;
};

export function parseDiff(text: string): DiffLine[] {
  return text.split("\n").map((line) => {
    if (line.startsWith("+++") || line.startsWith("---")) {
      return { kind: "meta", text: line };
    }
    if (line.startsWith("@@")) {
      return { kind: "hunk", text: line };
    }
    if (line.startsWith("+ … (") || line.startsWith("- … (")) {
      return { kind: "note", text: line };
    }
    if (line.startsWith("+ ")) {
      return { kind: "add", text: line.slice(2) };
    }
    if (line.startsWith("- ")) {
      return { kind: "del", text: line.slice(2) };
    }
    return { kind: "note", text: line };
  });
}

/// Rebuilds the diff for a stored `edit` tool call, whose arguments keep the
/// old and new text. `write` cannot be rebuilt: the previous file content is
/// gone by the time the transcript is reloaded.
export function historyDiff(name: string, args: unknown): string | undefined {
  if (name !== "edit" || !args || typeof args !== "object") {
    return undefined;
  }
  const record = args as {
    path?: string;
    edits?: { oldText?: string; newText?: string }[];
    old_string?: string;
    new_string?: string;
  };
  const path = record.path ?? "?";
  const edits =
    record.edits ??
    (record.old_string === undefined
      ? []
      : [{ oldText: record.old_string, newText: record.new_string }]);
  if (edits.length === 0) {
    return undefined;
  }
  const lines = [`--- ${path}`, `+++ ${path}`];
  edits.forEach((edit, index) => {
    lines.push(`@@ edit ${index + 1} @@`);
    for (const line of (edit.oldText ?? "").split("\n")) {
      lines.push(`- ${line}`);
    }
    for (const line of (edit.newText ?? "").split("\n")) {
      lines.push(`+ ${line}`);
    }
  });
  return lines.join("\n");
}

/// True when a permission detail is a diff preview rather than a command.
export function looksLikeDiff(text: string): boolean {
  return (
    text.startsWith("--- ") || text.startsWith("+++ ") || text.startsWith("@@ ")
  );
}

/// Added/removed line counts, for the collapsed tool card badge.
export function countChanges(text: string): { added: number; removed: number } {
  let added = 0;
  let removed = 0;
  for (const line of parseDiff(text)) {
    if (line.kind === "add") added += 1;
    if (line.kind === "del") removed += 1;
  }
  return { added, removed };
}
