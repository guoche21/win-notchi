import { getStatusColor, getPillColor, type SessionState } from '../types';

interface PillProps {
  sessions: SessionState[];
  onExpand: () => void;
}

export function Pill({ sessions, onExpand }: PillProps) {
  const color = getPillColor(sessions);
  const approveCount = sessions.filter(s => s.status === 'WaitingApprove').length;
  const askCount = sessions.filter(s => s.status === 'WaitingAsk').length;
  const urgent = approveCount + askCount;

  return (
    <div className="pill" onMouseEnter={onExpand} onClick={onExpand}>
      <div className="pill-dots">
        {sessions.slice(0, 5).map(s => (
          <span
            key={s.session_id}
            className="status-dot"
            style={{ background: getStatusColor(s.status) }}
          />
        ))}
        {sessions.length === 0 && (
          <span className="status-dot" style={{ background: '#5a6688' }} />
        )}
      </div>
      <span className="pill-sep" />
      <span className="pill-count" style={{ color }}>
        {sessions.length > 0
          ? `${sessions.length} session${sessions.length > 1 ? 's' : ''}`
          : 'no sessions'}
      </span>
      {urgent > 0 && (
        <span className="pill-urgent">{urgent}</span>
      )}
    </div>
  );
}
