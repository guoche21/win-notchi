import type { SessionState } from '../types';
import { ApproveBlock } from './ApproveBlock';
import { AskBlock } from './AskBlock';

interface SessionRowProps {
  session: SessionState;
  onApprove: (id: string, decision: string) => void;
  onAnswer: (id: string, answer: string) => void;
  onJump: (id: string) => void;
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

function statusLabel(session: SessionState): { text: string; className: string } {
  switch (session.status) {
    case 'Running':
      return {
        text: session.current_tool
          ? `${session.current_tool} · ${formatElapsed(session.elapsed_secs)}`
          : `Running · ${formatElapsed(session.elapsed_secs)}`,
        className: '',
      };
    case 'WaitingApprove':
      return { text: '⚡ Permission Request', className: 'warn' };
    case 'WaitingAsk':
      return { text: '? Asking', className: 'ask' };
    case 'Idle':
      return { text: `Idle · ${formatElapsed(session.elapsed_secs)}`, className: '' };
    default:
      return { text: 'Unknown', className: '' };
  }
}

function formatElapsed(secs: number): string {
  if (secs < 60) return `${secs}s`;
  const m = Math.floor(secs / 60);
  const s = secs % 60;
  return `${m}m ${s.toString().padStart(2, '0')}s`;
}

export function SessionRow({ session, onApprove, onAnswer, onJump }: SessionRowProps) {
  const { text, className } = statusLabel(session);
  const color = dotColor(session.status);

  return (
    <div className="session-row">
      <div className="session-row-header">
        <span className="status-dot" style={{ background: color, flexShrink: 0, marginTop: 1 }} />
        <div className="session-info">
          <div className="session-name" title={session.cwd}>
            {session.name} · {session.cwd.split(/[\\/]/).slice(-2, -1)[0] ?? ''}
          </div>
          <div className={`session-sub${className ? ` ${className}` : ''}`}>{text}</div>
        </div>
        <button
          className="jump-btn"
          onClick={(e) => { e.stopPropagation(); onJump(session.session_id); }}
        >
          Jump →
        </button>
      </div>

      {session.status === 'WaitingApprove' && session.pending?.kind === 'approve' && (
        <ApproveBlock
          pending={session.pending}
          onAllow={() => onApprove(session.session_id, 'allow')}
          onDeny={() => onApprove(session.session_id, 'deny')}
        />
      )}

      {session.status === 'WaitingAsk' && session.pending?.kind === 'ask' && (
        <AskBlock
          pending={session.pending}
          onAnswer={(answer) => onAnswer(session.session_id, answer)}
        />
      )}
    </div>
  );
}
