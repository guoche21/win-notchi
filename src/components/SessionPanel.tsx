import type { SessionState } from '../types';
import { SessionRow } from './SessionRow';

interface SessionPanelProps {
  sessions: SessionState[];
  onApprove: (id: string, decision: string) => void;
  onAnswer?: (id: string, answer: string) => void;
  onJump: (id: string) => void;
  highlightSessionId?: string | null;
}

export function SessionPanel({ sessions, onApprove, onAnswer, onJump, highlightSessionId }: SessionPanelProps) {
  // Sort: WaitingApprove first, then WaitingAsk, then Running, then Idle
  const sorted = [...sessions].sort((a, b) => {
    const priority = { WaitingApprove: 0, WaitingAsk: 1, Running: 2, Idle: 3 };
    return (priority[a.status] ?? 4) - (priority[b.status] ?? 4);
  });

  if (sorted.length === 0) {
    return (
      <div className="panel" style={{ padding: '12px 14px' }}>
        <div style={{ color: '#5a6688', fontSize: 11, textAlign: 'center' }}>
          No active Claude Code sessions
        </div>
      </div>
    );
  }

  return (
    <div className="panel">
      {sorted.map(session => (
        <SessionRow
          key={session.session_id}
          session={session}
          onApprove={onApprove}
          onAnswer={onAnswer}
          onJump={onJump}
          highlight={highlightSessionId === session.session_id}
        />
      ))}
    </div>
  );
}
