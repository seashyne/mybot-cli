import { invoke } from "@tauri-apps/api/core";
import type {
  BacklogItem,
  Bootstrap,
  Message,
  ModelChoice,
  ProviderModels,
  SessionHeader,
  StreamEvent,
  Suggestion,
  TodoItem,
} from "./types";

let boot: Bootstrap | null = null;

export async function bootstrap(): Promise<Bootstrap> {
  if (!boot) {
    boot = await invoke<Bootstrap>("bootstrap");
  }
  return boot;
}

export function cwd(): string {
  return boot?.cwd ?? "";
}

async function request<T>(path: string, init: RequestInit = {}): Promise<T> {
  const info = await bootstrap();
  const response = await fetch(`http://127.0.0.1:${info.port}${path}`, {
    ...init,
    headers: {
      "content-type": "application/json",
      authorization: `Bearer ${info.token}`,
      ...(init.headers ?? {}),
    },
  });
  if (!response.ok) {
    let detail = response.statusText;
    try {
      const body = (await response.json()) as { error?: string };
      detail = body.error ?? detail;
    } catch {
      // keep the status text
    }
    throw new Error(detail);
  }
  return (await response.json()) as T;
}

export async function listSessions(): Promise<SessionHeader[]> {
  const body = await request<{ sessions: SessionHeader[] }>("/api/sessions");
  return body.sessions;
}

export async function createSession(
  model?: string,
): Promise<{ id: string; provider: string; model: string }> {
  return request("/api/sessions", {
    method: "POST",
    body: JSON.stringify(model ? { model } : {}),
  });
}

/// Providers and models a frontend may switch to.
export async function listModels(): Promise<ProviderModels[]> {
  const body = await request<{ providers: ProviderModels[] }>("/api/models");
  return body.providers;
}

/// Switches the provider/model of a session without dropping its history.
export async function switchModel(session: string, model: string): Promise<ModelChoice> {
  return request<ModelChoice>(`/api/sessions/${session}/model`, {
    method: "POST",
    body: JSON.stringify({ model }),
  });
}

export async function sessionMessages(
  id: string,
): Promise<{
  provider: string;
  model: string;
  messages: Message[];
  todos: TodoItem[];
  suggestions: Suggestion[];
}> {
  return request<{
    provider: string;
    model: string;
    messages: Message[];
    todos: TodoItem[];
    suggestions: Suggestion[];
  }>(`/api/sessions/${id}`);
}

/// Adds suggested tasks to the project backlog and clears them from the session.
export async function addToBacklog(
  session: string,
  items: Suggestion[],
): Promise<BacklogItem[]> {
  const body = await request<{ items: BacklogItem[] }>("/api/backlog", {
    method: "POST",
    body: JSON.stringify({
      session,
      items: items.map((item) => ({ content: item.title, priority: item.priority })),
    }),
  });
  return body.items;
}

export async function answerApproval(id: string, decision: string): Promise<void> {
  await request(`/api/approvals/${id}`, {
    method: "POST",
    body: JSON.stringify({ decision }),
  });
}

/// Sends one turn and feeds every streamed event to `onEvent`.
export async function sendTurn(
  session: string,
  input: string,
  onEvent: (event: StreamEvent) => void,
  signal: AbortSignal,
): Promise<void> {
  const info = await bootstrap();
  const response = await fetch(
    `http://127.0.0.1:${info.port}/api/sessions/${session}/turn`,
    {
      method: "POST",
      headers: {
        "content-type": "application/json",
        authorization: `Bearer ${info.token}`,
      },
      body: JSON.stringify({ input }),
      signal,
    },
  );
  if (!response.ok || !response.body) {
    throw new Error(`turn failed with ${response.status}`);
  }
  const reader = response.body.getReader();
  const decoder = new TextDecoder();
  let buffer = "";
  for (;;) {
    const { value, done } = await reader.read();
    if (done) break;
    buffer += decoder.decode(value, { stream: true });
    let split = buffer.indexOf("\n\n");
    while (split >= 0) {
      const chunk = buffer.slice(0, split);
      buffer = buffer.slice(split + 2);
      const data = chunk
        .split("\n")
        .filter((line) => line.startsWith("data:"))
        .map((line) => line.slice(5).trim())
        .join("\n");
      if (data) {
        onEvent(JSON.parse(data) as StreamEvent);
      }
      split = buffer.indexOf("\n\n");
    }
  }
}
