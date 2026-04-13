import { getStatusColor, getPillColor, type SessionState } from '../types';

interface PillProps {
  sessions: SessionState[];
  onExpand: () => void;
}

const STATUS_PRIORITY = { WaitingApprove: 0, WaitingAsk: 1, Running: 2, Idle: 3 } as const;

export function Pill({ sessions, onExpand }: PillProps) {
  const color = getPillColor(sessions);
  const approveCount = sessions.filter(s => s.status === 'WaitingApprove').length;
  const askCount = sessions.filter(s => s.status === 'WaitingAsk').length;
  const urgent = approveCount + askCount;

  // Same priority order as SessionPanel so dots match panel rows positionally
  const sorted = [...sessions].sort((a, b) =>
    ((STATUS_PRIORITY[a.status] ?? 4) - (STATUS_PRIORITY[b.status] ?? 4))
  );

  return (
    <div className="pill" onMouseEnter={onExpand} onClick={onExpand}>
      <div className="pill-dots">
        {sorted.slice(0, 5).map(s => (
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
        <span className="pill-count-n">
          {sessions.length > 0 ? sessions.length : 'no'}
        </span>
        <span className="pill-count-w">
          {sessions.length > 1 ? 'sessions' : 'session'}
        </span>
      </span>
      {urgent > 0
        ? <span className="pill-urgent">{urgent}</span>
        : <span className="pill-spacer" aria-hidden="true" />
      }
    </div>
  );
}
