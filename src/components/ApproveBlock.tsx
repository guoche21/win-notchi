import { getSuggestionPrimary, getSuggestionSecondary, type PendingInfo, type PermissionSuggestion } from '../types';

interface ApproveBlockProps {
  pending: PendingInfo;
  onAllow: (updatedPermissions?: PermissionSuggestion[]) => void;
  onDeny: () => void;
}

export function ApproveBlock({ pending, onAllow, onDeny }: ApproveBlockProps) {
  const suggestions = pending.suggestions ?? [];

  return (
    <div className="approve-block">
      <div className="approve-content">
        <div className="approve-tool-label">Tool: {pending.tool_name ?? 'Unknown'}</div>
        {pending.description && (
          <div className="approve-desc">{pending.description}</div>
        )}
      </div>

      <div className="approve-options">
        {suggestions.map((s, i) => (
          <button key={i} className="approve-option-btn" onClick={() => onAllow([s])}>
            <span className="approve-option-label">{getSuggestionPrimary(s)}</span>
            <span className="approve-option-desc">{getSuggestionSecondary(s)}</span>
          </button>
        ))}
        <button className="approve-option-btn approve-allow-once" onClick={() => onAllow()}>
          <span className="approve-option-label">Allow once</span>
          <span className="approve-option-desc">One-time, no setting change</span>
        </button>
      </div>

      <div className="approve-deny-row">
        <span className="approve-deny-hint" onClick={onDeny}>✕ Deny</span>
      </div>
    </div>
  );
}
