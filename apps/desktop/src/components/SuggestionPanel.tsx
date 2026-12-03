import type { Suggestion } from "../types";

/// Follow-up tasks the agent proposed after finishing work. The user can push
/// them into the durable project backlog.
export function SuggestionPanel({
  suggestions,
  onAdd,
  onDismiss,
}: {
  suggestions: Suggestion[];
  onAdd: (items: Suggestion[]) => void;
  onDismiss: () => void;
}) {
  if (suggestions.length === 0) return null;
  return (
    <section className="suggestions">
      <header>
        <span>next steps</span>
        <span className="suggestion-actions">
          <button onClick={() => onAdd(suggestions)}>add all to backlog</button>
          <button onClick={onDismiss}>dismiss</button>
        </span>
      </header>
      <ul>
        {suggestions.map((item, index) => (
          <li key={`${index}-${item.title}`}>
            <span className="suggestion-index">{index + 1}.</span>
            <span className="suggestion-title">{item.title}</span>
            {item.why ? <span className="suggestion-why">{item.why}</span> : null}
            <span className="suggestion-priority">{item.priority}</span>
            <button
              className="suggestion-add"
              title="Add to backlog"
              onClick={() => onAdd([item])}
            >
              +
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}
