import { useEffect, useRef } from "react";
import type { Message, ToolCard } from "../types";
import { countChanges, historyDiff } from "../diff";
import { DiffView } from "./DiffView";

type Item =
  | { kind: "user"; text: string }
  | { kind: "assistant"; text: string }
  | { kind: "thinking"; text: string }
  | { kind: "tool"; card: ToolCard };

type Live = {
  text: string;
  thinking: string;
  tools: ToolCard[];
} | null;

function flatten(messages: Message[]): Item[] {
  const items: Item[] = [];
  for (const message of messages) {
    if (message.role === "user") {
      items.push({ kind: "user", text: message.content });
      continue;
    }
    if (message.role === "assistant") {
      for (const block of message.content) {
        if (block.type === "text" && block.text.trim()) {
          items.push({ kind: "assistant", text: block.text });
        } else if (block.type === "thinking" && block.text.trim()) {
          items.push({ kind: "thinking", text: block.text });
        } else if (block.type === "tool_call") {
          items.push({
            kind: "tool",
            card: {
              id: block.id,
              name: block.name,
              summary: "",
              status: "done",
              content: "",
              diff: historyDiff(block.name, block.arguments),
            },
          });
        }
      }
      continue;
    }
    for (const result of message.results) {
      const card = [...items]
        .reverse()
        .find((item): item is Extract<Item, { kind: "tool" }> => item.kind === "tool" && item.card.id === result.tool_call_id);
      if (card) {
        card.card = {
          ...card.card,
          status: result.is_error ? "error" : "done",
          content: result.content,
        };
      }
    }
  }
  return items;
}

export function Transcript({ messages, live }: { messages: Message[]; live: Live }) {
  const bottom = useRef<HTMLDivElement>(null);
  const items = flatten(messages);

  useEffect(() => {
    bottom.current?.scrollIntoView({ behavior: "smooth", block: "end" });
  }, [messages, live?.text, live?.tools.length]);

  return (
    <div className="transcript">
      {items.length === 0 && !live ? (
        <div className="empty">
          <h2>mybot</h2>
          <p>Ask for a change, a review, or an explanation. Tools run in your working directory.</p>
        </div>
      ) : null}

      {items.map((item, index) => (
        <Row key={index} item={item} />
      ))}

      {live ? (
        <>
          {live.thinking ? (
            <div className="row assistant">
              <details className="thinking">
                <summary>thinking</summary>
                <pre>{live.thinking}</pre>
              </details>
            </div>
          ) : null}
          {live.tools.map((card) => (
            <div className="row assistant" key={card.id}>
              <ToolCardView card={card} />
            </div>
          ))}
          {live.text ? (
            <div className="row assistant">
              <div className="bubble">{live.text}</div>
            </div>
          ) : null}
        </>
      ) : null}

      <div ref={bottom} />
    </div>
  );
}

function Row({ item }: { item: Item }) {
  if (item.kind === "user") {
    return (
      <div className="row user">
        <div className="bubble">{item.text}</div>
      </div>
    );
  }
  if (item.kind === "assistant") {
    return (
      <div className="row assistant">
        <div className="bubble">{item.text}</div>
      </div>
    );
  }
  if (item.kind === "thinking") {
    return (
      <div className="row assistant">
        <details className="thinking">
          <summary>thinking</summary>
          <pre>{item.text}</pre>
        </details>
      </div>
    );
  }
  return (
    <div className="row assistant">
      <ToolCardView card={item.card} />
    </div>
  );
}

function ToolCardView({ card }: { card: ToolCard }) {
  const changes = card.diff ? countChanges(card.diff) : null;
  return (
    <details className={`tool ${card.status}`} open={card.status === "error"}>
      <summary>
        <span className="tool-name">{card.name}</span>
        {card.summary ? <span className="tool-summary">{card.summary}</span> : null}
        {changes ? (
          <span className="diff-badge">
            {changes.added > 0 ? <span className="added">+{changes.added}</span> : null}
            {changes.removed > 0 ? <span className="removed">−{changes.removed}</span> : null}
          </span>
        ) : null}
        <span className="tool-status">{card.status}</span>
      </summary>
      {card.diff ? <DiffView text={card.diff} /> : null}
      {card.content ? <pre>{card.content}</pre> : null}
    </details>
  );
}
