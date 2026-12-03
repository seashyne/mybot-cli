import { useEffect, useMemo, useRef, useState } from "react";
import type {
  ApprovalEvent,
  Message,
  ModelChoice,
  ProviderModels,
  SessionHeader,
  StreamEvent,
  Suggestion,
  TodoItem,
  ToolCard,
} from "./types";
import {
  addToBacklog,
  answerApproval,
  createSession,
  listModels,
  listSessions,
  sendTurn,
  sessionMessages,
  switchModel,
} from "./api";
import { Transcript } from "./components/Transcript";
import { Composer } from "./components/Composer";
import { ApprovalBar } from "./components/ApprovalBar";
import { ModelMenu } from "./components/ModelMenu";
import { SuggestionPanel } from "./components/SuggestionPanel";
import { TodoPanel } from "./components/TodoPanel";

type Live = {
  text: string;
  thinking: string;
  tools: ToolCard[];
  usage: { input: number; output: number } | null;
};

const emptyLive = (): Live => ({ text: "", thinking: "", tools: [], usage: null });

export default function App() {
  const [sessions, setSessions] = useState<SessionHeader[]>([]);
  const [active, setActive] = useState<string | null>(null);
  const [messages, setMessages] = useState<Message[]>([]);
  const [todos, setTodos] = useState<TodoItem[]>([]);
  const [suggestions, setSuggestions] = useState<Suggestion[]>([]);
  const [live, setLive] = useState<Live | null>(null);
  const [approval, setApproval] = useState<ApprovalEvent | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [providers, setProviders] = useState<ProviderModels[]>([]);
  const [choice, setChoice] = useState<ModelChoice | null>(null);
  const [menuOpen, setMenuOpen] = useState(false);
  const [switching, setSwitching] = useState(false);
  const abort = useRef<AbortController | null>(null);
  const initialized = useRef(false);

  useEffect(() => {
    if (initialized.current) return;
    initialized.current = true;
    void refresh();
    void loadModels();
  }, []);

  async function loadModels() {
    try {
      setProviders(await listModels());
    } catch (problem) {
      setError(String(problem));
    }
  }

  async function refresh() {
    try {
      const list = await listSessions();
      setSessions(list);
      if (list.length === 0) {
        await start();
      } else if (!active) {
        await open(list[0].id);
      }
    } catch (problem) {
      setError(String(problem));
    }
  }

  async function open(id: string) {
    setActive(id);
    setLive(null);
    setApproval(null);
    setMenuOpen(false);
    try {
      const body = await sessionMessages(id);
      setMessages(body.messages);
      setTodos(body.todos ?? []);
      setSuggestions(body.suggestions ?? []);
      setChoice({ provider: body.provider, model: body.model });
    } catch (problem) {
      setError(String(problem));
    }
  }

  async function start() {
    try {
      const pinned = choice ? `${choice.provider}/${choice.model}` : undefined;
      const created = await createSession(pinned);
      setSessions((current) => [
        {
          id: created.id,
          cwd: "",
          provider: created.provider,
          model: created.model,
          created_at: new Date().toISOString(),
        },
        ...current,
      ]);
      setActive(created.id);
      setMessages([]);
      setTodos([]);
      setSuggestions([]);
      setLive(null);
      setChoice({ provider: created.provider, model: created.model });
    } catch (problem) {
      setError(String(problem));
    }
  }

  async function pickModel(next: ModelChoice) {
    setMenuOpen(false);
    if (!active) {
      setChoice(next);
      return;
    }
    setSwitching(true);
    try {
      const applied = await switchModel(active, `${next.provider}/${next.model}`);
      setChoice(applied);
      setSessions((current) =>
        current.map((session) =>
          session.id === active
            ? { ...session, provider: applied.provider, model: applied.model }
            : session,
        ),
      );
    } catch (problem) {
      setError(String(problem));
    } finally {
      setSwitching(false);
    }
  }

  function handle(event: StreamEvent) {
    if (event.type === "approval") {
      setApproval(event);
      return;
    }
    if (event.type === "todos") {
      setTodos(event.todos);
      return;
    }
    if (event.type === "suggestions") {
      setSuggestions(event.suggestions);
      return;
    }
    setLive((current) => {
      const next = current ?? emptyLive();
      switch (event.type) {
        case "text_delta":
          return { ...next, text: next.text + event.text };
        case "thinking_delta":
          return { ...next, thinking: next.thinking + event.text };
        case "tool_call":
          return {
            ...next,
            tools: [
              ...next.tools,
              {
                id: event.id,
                name: event.name,
                summary: event.summary,
                status: "queued",
                content: "",
                diff: event.diff ?? undefined,
              },
            ],
          };
        case "tool_start":
          return {
            ...next,
            tools: next.tools.map((tool) =>
              tool.id === event.id ? { ...tool, status: "running" } : tool,
            ),
          };
        case "tool_end":
          return {
            ...next,
            tools: next.tools.map((tool) =>
              tool.id === event.id
                ? { ...tool, status: event.isError ? "error" : "done", content: event.content }
                : tool,
            ),
          };
        case "usage":
          return { ...next, usage: { input: event.input, output: event.output } };
        case "error":
        case "failed":
          setError(event.message);
          return next;
        default:
          return next;
      }
    });
  }

  async function send(input: string) {
    if (!active || busy) return;
    setError(null);
    setBusy(true);
    setLive(emptyLive());
    const controller = new AbortController();
    abort.current = controller;
    try {
      await sendTurn(active, input, handle, controller.signal);
      const body = await sessionMessages(active);
      setMessages(body.messages);
      setSuggestions(body.suggestions ?? []);
      await refresh();
    } catch (problem) {
      if (!controller.signal.aborted) {
        setError(String(problem));
      }
    } finally {
      setBusy(false);
      setLive(null);
      abort.current = null;
      setApproval(null);
    }
  }

  function stop() {
    abort.current?.abort();
  }

  async function decide(decision: "allow_once" | "allow_always" | "deny") {
    if (!approval) return;
    const current = approval;
    setApproval(null);
    try {
      await answerApproval(current.id, decision);
    } catch (problem) {
      setError(String(problem));
    }
  }

  async function acceptSuggestions(items: Suggestion[]) {
    if (!active || items.length === 0) return;
    try {
      await addToBacklog(active, items);
      setSuggestions((current) =>
        current.filter((left) => !items.some((item) => item.title === left.title)),
      );
    } catch (problem) {
      setError(String(problem));
    }
  }

  const title = useMemo(() => {
    const found = sessions.find((session) => session.id === active);
    return found ? found.id.slice(0, 8) : "mybot";
  }, [sessions, active]);

  return (
    <div className="app">
      <aside className="sidebar">
        <div className="brand">mybot</div>
        <button className="new-session" onClick={() => void start()}>
          New session
        </button>
        <ul className="sessions">
          {sessions.map((session) => (
            <li key={session.id}>
              <button
                className={session.id === active ? "session active" : "session"}
                onClick={() => void open(session.id)}
              >
                <span className="session-id">{session.id.slice(0, 8)}</span>
                <span className="session-model">{session.model || "session"}</span>
              </button>
            </li>
          ))}
        </ul>
      </aside>

      <main className="main">
        <header className="header">
          <div className="header-left">
            <span>{title}</span>
            <button
              className="model-button"
              disabled={switching}
              onClick={() => setMenuOpen((open) => !open)}
            >
              {switching
                ? "switching…"
                : choice
                  ? `${choice.provider}/${choice.model}`
                  : "model"}
            </button>
          </div>
          {live?.usage ? (
            <span className="usage">
              {live.usage.input} in / {live.usage.output} out
            </span>
          ) : null}
        </header>

        {menuOpen ? (
          <ModelMenu
            providers={providers}
            current={choice}
            busy={switching}
            onPick={(next) => void pickModel(next)}
            onClose={() => setMenuOpen(false)}
          />
        ) : null}

        <Transcript messages={messages} live={live} />

        {error ? (
          <div className="error" onClick={() => setError(null)}>
            {error}
          </div>
        ) : null}

        {approval ? <ApprovalBar approval={approval} onDecide={decide} /> : null}

        <SuggestionPanel
          suggestions={suggestions}
          onAdd={(items) => void acceptSuggestions(items)}
          onDismiss={() => setSuggestions([])}
        />

        <TodoPanel todos={todos} />

        <Composer busy={busy} disabled={!active} onSend={send} onStop={stop} />
      </main>
    </div>
  );
}
