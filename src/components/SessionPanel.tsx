import { useState } from 'react';
import type { SessionState } from '../types';
import { SessionRow } from './SessionRow';

interface SessionPanelProps {
  sessions: SessionState[];
  onApprove: (id: string, decision: string) => void;
  onAnswer?: (id: string, answer: string) => void;
  onJump: (id: string) => void;
  onQuit: () => void;
  highlightSessionId?: string | null;
}

function PowerIcon() {
  return (
    <svg width="12" height="12" viewBox="0 0 24 24" fill="none"
         stroke="currentColor" strokeWidth="2.5" strokeLinecap="round" strokeLinejoin="round">
      <path d="M18.36 6.64a9 9 0 1 1-12.73 0"/>
      <line x1="12" y1="2" x2="12" y2="12"/>
    </svg>
  );
}

function QuitFooter({ onQuit }: { onQuit: () => void }) {
  const [hovered, setHovered] = useState(false);
  return (
    <div style={{
      display: 'flex',
      justifyContent: 'flex-end',
      padding: '7px 14px 9px',
      borderTop: '1px solid rgba(255, 255, 255, 0.07)',
    }}>
      <button
        onClick={onQuit}
        onMouseEnter={() => setHovered(true)}
        onMouseLeave={() => setHovered(false)}
        style={{
          display: 'flex',
          alignItems: 'center',
          gap: 5,
          background: hovered ? 'rgba(248, 113, 113, 0.08)' : 'none',
          border: 'none',
          color: '#f87171',
          fontSize: 12,
          cursor: 'pointer',
          padding: '4px 8px',
          borderRadius: 5,
          opacity: hovered ? 1 : 0.55,
          transition: 'opacity 150ms ease, background 150ms ease',
          lineHeight: 1,
        }}
      >
        <PowerIcon />
        Quit
      </button>
    </div>
  );
}

export function SessionPanel({ sessions, onApprove, onAnswer, onJump, onQuit, highlightSessionId }: SessionPanelProps) {
  // Sort: WaitingApprove first, then WaitingAsk, then Running, then Idle
  const sorted = [...sessions].sort((a, b) => {
    const priority = { WaitingApprove: 0, WaitingAsk: 1, Running: 2, Idle: 3 };
    return (priority[a.status] ?? 4) - (priority[b.status] ?? 4);
  });

  if (sorted.length === 0) {
    return (
      <div className="panel">
        <div style={{ color: 'rgba(255,255,255,0.30)', fontSize: 12, textAlign: 'center', padding: '12px 14px', letterSpacing: '-0.1px' }}>
          No active Claude Code sessions
        </div>
        <QuitFooter onQuit={onQuit} />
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
      <QuitFooter onQuit={onQuit} />
    </div>
  );
}
