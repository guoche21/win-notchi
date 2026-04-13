import { getSuggestionPrimary, getSuggestionSecondary, type PendingInfo, type PermissionSuggestion } from '../types';

interface ApproveBlockProps {
  pending: PendingInfo;
  onAllow: (updatedPermissions?: PermissionSuggestion[]) => void;
  onDeny: () => void;
}

function parseToolDesc(description: string | null | undefined): string {
  if (!description) return '';
  try {
    const obj = JSON.parse(description);
    // Show the most human-readable field
    if (typeof obj.file_path === 'string') return obj.file_path;
    if (typeof obj.command === 'string') return obj.command;
    if (typeof obj.url === 'string') return obj.url;
    if (typeof obj.query === 'string') return obj.query;
    if (typeof obj.path === 'string') return obj.path;
    // Fallback: first string value
    const first = Object.values(obj).find(v => typeof v === 'string');
    if (first) return first as string;
  } catch {}
  return description;
}

export function ApproveBlock({ pending, onAllow, onDeny }: ApproveBlockProps) {
  const suggestions = pending.suggestions ?? [];
  const descText = parseToolDesc(pending.description);

  return (
    <div className="approve-block">
      <div className="approve-content">
        <div className="approve-tool-label">{pending.tool_name ?? 'Unknown'}</div>
        {descText && (
          <div className="approve-desc">{descText}</div>
        )}
      </div>

      <div className="approve-options">
        <button className="approve-option-btn approve-deny-btn" onClick={onDeny}>
          <span className="approve-option-label">Deny</span>
        </button>
        <button className="approve-option-btn approve-allow-once" onClick={() => onAllow()}>
          <span className="approve-option-label">Allow once</span>
          <span className="approve-option-desc">One-time, no setting change</span>
        </button>
        {suggestions.map((s, i) => (
          <button key={i} className="approve-option-btn" onClick={() => onAllow([s])}>
            <span className="approve-option-label">{getSuggestionPrimary(s)}</span>
            <span className="approve-option-desc">{getSuggestionSecondary(s)}</span>
          </button>
        ))}
      </div>
    </div>
  );
}
