import { useState } from "react";

type Props = {
  busy: boolean;
  disabled: boolean;
  onSend: (input: string) => void;
  onStop: () => void;
};

export function Composer({ busy, disabled, onSend, onStop }: Props) {
  const [value, setValue] = useState("");

  function submit() {
    const input = value.trim();
    if (!input || busy || disabled) return;
    setValue("");
    onSend(input);
  }

  return (
    <div className="composer">
      <textarea
        value={value}
        placeholder={disabled ? "Create a session to start" : "Ask mybot to do something…"}
        onChange={(event) => setValue(event.target.value)}
        onKeyDown={(event) => {
          if (event.key === "Enter" && !event.shiftKey) {
            event.preventDefault();
            submit();
          }
        }}
        rows={3}
      />
      <div className="composer-actions">
        {busy ? (
          <button className="stop" onClick={onStop}>
            Stop
          </button>
        ) : (
          <button className="send" onClick={submit} disabled={disabled || !value.trim()}>
            Send
          </button>
        )}
      </div>
    </div>
  );
}
