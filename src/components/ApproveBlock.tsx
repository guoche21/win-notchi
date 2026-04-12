import { getSuggestionLabel, type PendingInfo, type PermissionSuggestion } from '../types';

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
        <div className="approve-tool-label">
          Tool: {pending.tool_name ?? 'Unknown'}
        </div>
        {pending.description && (
          <div className="approve-desc">{pending.description}</div>
        )}
      </div>

      {suggestions.length > 0 && (
        <div className="approve-suggestions">
          {suggestions.map((s, i) => (
            <button
              key={i}
              className="btn-suggestion"
              onClick={() => onAllow([s])}
              title={JSON.stringify(s, null, 2)}
            >
              {getSuggestionLabel(s)}
            </button>
          ))}
        </div>
      )}

      <div className="approve-actions">
        <button className="btn-deny" onClick={onDeny}>Deny</button>
        <button className="btn-allow" onClick={() => onAllow()}>
          {suggestions.length > 0 ? 'Allow Once' : 'Allow'}
        </button>
      </div>
    </div>
  );
}
