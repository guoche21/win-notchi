import type { SessionState } from '../types';

interface PillProps {
  sessions: SessionState[];
  onExpand: () => void;
}

function statusColor(sessions: SessionState[]): string {
  if (sessions.some(s => s.status === 'WaitingApprove')) return '#fbbf24';
  if (sessions.some(s => s.status === 'WaitingAsk')) return '#a78bfa';
  if (sessions.some(s => s.status === 'Running')) return '#4ade80';
  return '#5a6688';
}

export function Pill({ sessions, onExpand }: PillProps) {
  const color = statusColor(sessions);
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
            style={{ background: dotColor(s.status) }}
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

function dotColor(status: SessionState['status']): string {
  switch (status) {
    case 'Running': return '#4ade80';
    case 'WaitingApprove': return '#fbbf24';
    case 'WaitingAsk': return '#a78bfa';
    case 'Idle': return '#22d3ee';
    default: return '#5a6688';
  }
}
