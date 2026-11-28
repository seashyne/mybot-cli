import type { ApprovalEvent } from "../types";

type Props = {
  approval: ApprovalEvent;
  onDecide: (decision: "allow_once" | "allow_always" | "deny") => void;
};

export function ApprovalBar({ approval, onDecide }: Props) {
  return (
    <div className="approval">
      <div className="approval-text">
        <strong>{approval.tool}</strong>
        <span>{approval.summary}</span>
        {approval.detail ? <pre>{approval.detail}</pre> : null}
      </div>
      <div className="approval-actions">
        <button onClick={() => onDecide("deny")}>Deny</button>
        <button onClick={() => onDecide("allow_once")}>Allow once</button>
        <button className="primary" onClick={() => onDecide("allow_always")}>
          Always
        </button>
      </div>
    </div>
  );
}
