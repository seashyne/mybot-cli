export type Bootstrap = {
  port: number;
  token: string;
  cwd: string;
};

export type Block =
  | { type: "text"; text: string }
  | { type: "thinking"; text: string; signature?: string }
  | { type: "tool_call"; id: string; name: string; arguments: unknown };

export type ToolResult = {
  tool_call_id: string;
  tool_name: string;
  content: string;
  is_error: boolean;
};

export type Message =
  | { role: "user"; content: string }
  | { role: "assistant"; content: Block[] }
  | { role: "tool_results"; results: ToolResult[] };

export type SessionHeader = {
  id: string;
  cwd: string;
  provider: string;
  model: string;
  created_at: string;
};

/// One provider from `GET /api/models` and the models it offers.
export type ProviderModels = {
  name: string;
  kind: string;
  ready: boolean;
  configured_model: string;
  models: string[];
};

export type ModelChoice = {
  provider: string;
  model: string;
};

/// One item from the session todo list.
export type TodoItem = {
  content: string;
  status: string;
  priority: string;
};

/// One follow-up task proposed by the agent after finishing work.
export type Suggestion = {
  title: string;
  why: string;
  priority: string;
};

export type BacklogItem = {
  id: string;
  content: string;
  status: string;
  priority: string;
};

export type AgentEvent =
  | { type: "turn_start"; step: number }
  | { type: "text_delta"; text: string }
  | { type: "thinking_delta"; text: string }
  | { type: "tool_call"; id: string; name: string; summary: string; diff?: string | null }
  | { type: "tool_start"; id: string; name: string }
  | { type: "tool_end"; id: string; name: string; content: string; isError: boolean }
  | { type: "usage"; input: number; output: number }
  | { type: "turn_end"; stopReason: string }
  | { type: "model"; model: string }
  | { type: "retry"; attempt: number; maxRetries: number; delayMs: number; error: string }
  | { type: "compact_start"; messages: number; tokens: number }
  | { type: "compact_end"; status: string }
  | { type: "done"; stopReason: string }
  | { type: "todos"; todos: TodoItem[] }
  | { type: "suggestions"; suggestions: Suggestion[] }
  | { type: "team"; team: unknown }
  | { type: "error"; message: string }
  | { type: "failed"; message: string };

export type ApprovalEvent = {
  type: "approval";
  id: string;
  tool: string;
  summary: string;
  detail: string;
};

export type StreamEvent = AgentEvent | ApprovalEvent;

export type ToolCard = {
  id: string;
  name: string;
  summary: string;
  status: "queued" | "running" | "done" | "error";
  content: string;
  /// Diff preview for `edit`/`write`, when the backend sent one.
  diff?: string;
};
