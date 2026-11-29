import { parseDiff } from "../diff";

/// Colorized rendering of a `--- / +++ / @@` diff preview.
export function DiffView({ text }: { text: string }) {
  const lines = parseDiff(text);
  return (
    <div className="diff">
      {lines.map((line, index) => (
        <span key={index} className={`diff-line ${line.kind}`}>
          {line.text || " "}
        </span>
      ))}
    </div>
  );
}
