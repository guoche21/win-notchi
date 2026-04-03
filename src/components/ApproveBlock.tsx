import type { PendingInfo } from '../types';

interface ApproveBlockProps {
  pending: PendingInfo;
  onAllow: () => void;
  onDeny: () => void;
}

export function ApproveBlock({ pending, onAllow, onDeny }: ApproveBlockProps) {
  return (
    <div className="approve-block">
      <div className="approve-content">
        <div className="approve-tool-label">
          Tool: {pending.tool_name ?? 'Unknown'}
        </div>
        {pending.description && (
          <div className="approve-desc">{pending.description}</div>
        )}
      </div>
      <div className="approve-actions">
        <button className="btn-deny" onClick={onDeny}>Deny</button>
        <button className="btn-allow" onClick={onAllow}>Allow</button>
      </div>
    </div>
  );
}
