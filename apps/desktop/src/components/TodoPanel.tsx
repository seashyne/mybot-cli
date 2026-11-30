import type { TodoItem } from "../types";

/// Session todo list restored from the ledger or streamed by `todowrite`.
export function TodoPanel({ todos }: { todos: TodoItem[] }) {
  if (todos.length === 0) return null;
  const open = todos.filter((todo) => todo.status !== "completed").length;
  const visible = todos.slice(0, 6);
  return (
    <section className="todos">
      <header>
        todos · {open} open · {todos.length} total
      </header>
      <ul>
        {visible.map((todo, index) => (
          <li key={`${index}-${todo.content}`} className={todo.status}>
            <span className="todo-marker">
              {todo.status === "completed" ? "x" : todo.status === "in_progress" ? "~" : " "}
            </span>
            <span className="todo-content">{todo.content}</span>
            <span className="todo-priority">{todo.priority}</span>
          </li>
        ))}
      </ul>
      {todos.length > visible.length ? (
        <footer>+{todos.length - visible.length} more</footer>
      ) : null}
    </section>
  );
}
