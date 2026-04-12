import { useEffect, useState } from 'react';
import { getStatusColor, type SessionState, type PermissionSuggestion } from '../types';
import { ApproveBlock } from './ApproveBlock';
import { AskBlock } from './AskBlock';

/** Ticks every second, computing elapsed from started_at (Unix ms). */
function useElapsedSecs(startedAtMs: number): number {
  const [elapsed, setElapsed] = useState(() =>
    Math.floor((Date.now() - startedAtMs) / 1000)
  );
  useEffect(() => {
    const id = setInterval(
      () => setElapsed(Math.floor((Date.now() - startedAtMs) / 1000)),
      1000
    );
    return () => clearInterval(id);
  }, [startedAtMs]);
  return elapsed;
}

interface SessionRowProps {
  session: SessionState;
  onApprove: (id: string, decision: string, updatedPermissions?: PermissionSuggestion[]) => void;
  onAnswer?: (id: string, updatedInput: Record<string, unknown> | null) => void;
  onJump: (id: string) => void;
  highlight?: boolean;
}

function statusLabel(session: SessionState, highlight: boolean | undefined, elapsedSecs: number): { text: string; className: string } {
  switch (session.status) {
    case 'Running':
      return {
        text: session.current_tool
          ? `${session.current_tool} · ${formatElapsed(elapsedSecs)}`
          : `Running · ${formatElapsed(elapsedSecs)}`,
        className: 'running',
      };
    case 'WaitingApprove':
      return { text: '⚡ Permission Request', className: 'warn' };
    case 'WaitingAsk':
      return { text: '? Asking', className: 'ask' };
    case 'Idle': {
      const hint = highlight ? 'Done! Click to jump for more detail' : '';
      return { text: hint || `Idle · ${formatElapsed(elapsedSecs)}`, className: highlight ? 'idle-hint done-hint' : '' };
    }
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

export function SessionRow({ session, onApprove, onAnswer, onJump, highlight }: SessionRowProps) {
  const elapsedSecs = useElapsedSecs(session.started_at);
  const { text, className } = statusLabel(session, highlight, elapsedSecs);
  const color = getStatusColor(session.status);

  return (
    <div className="session-row">
      <div className="session-row-header" onClick={() => onJump(session.session_id)}>
        <span className="status-dot" style={{ background: color, flexShrink: 0, marginTop: 1 }} />
        <div className="session-info">
          <div className="session-name" title={session.cwd}>
            {session.name} · {session.cwd.split(/[\\/]/).slice(-2, -1)[0] ?? ''}
          </div>
          <div className={`session-sub${className ? ` ${className}` : ''}`}>{text}</div>
        </div>
      </div>

      {session.status === 'WaitingApprove' && session.pending?.kind === 'approve' && (
        <ApproveBlock
          pending={session.pending}
          onAllow={(perms) => onApprove(session.session_id, 'allow', perms)}
          onDeny={() => onApprove(session.session_id, 'deny')}
        />
      )}

      {session.status === 'WaitingAsk' && session.pending?.kind === 'ask' && (
        <AskBlock
          pending={session.pending}
          onAnswer={onAnswer ? (input) => onAnswer(session.session_id, input) : undefined}
          onTerminal={onAnswer ? () => onAnswer(session.session_id, null) : undefined}
        />
      )}
    </div>
  );
}
