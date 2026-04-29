import { useState } from 'react';
import type { SessionState, PermissionSuggestion } from '../types';
import { SessionRow } from './SessionRow';

interface SessionPanelProps {
  sessions: SessionState[];
  onApprove: (id: string, decision: string, updatedPermissions?: PermissionSuggestion[]) => void;
  onAnswer?: (id: string, updatedInput: Record<string, unknown> | null) => void;
  onJump: (id: string) => void;
  onQuit: () => void;
  onHide: () => void;
  highlightSessionId?: string | null;
}

function EyeOffIcon() {
  return (
    <svg width="12" height="12" viewBox="0 0 24 24" fill="none"
         stroke="currentColor" strokeWidth="2.5" strokeLinecap="round" strokeLinejoin="round">
      <path d="M17.94 17.94A10.07 10.07 0 0 1 12 20c-7 0-11-8-11-8a18.45 18.45 0 0 1 5.06-5.94"/>
      <path d="M9.9 4.24A9.12 9.12 0 0 1 12 4c7 0 11 8 11 8a18.5 18.5 0 0 1-2.16 3.19"/>
      <path d="M14.12 14.12a3 3 0 1 1-4.24-4.24"/>
      <line x1="1" y1="1" x2="23" y2="23"/>
    </svg>
  );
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

function FooterBtn({ onClick, color, hoverBg, icon, label }: {
  onClick: () => void;
  color: string;
  hoverBg: string;
  icon: React.ReactNode;
  label: string;
}) {
  const [hovered, setHovered] = useState(false);
  return (
    <button
      onClick={onClick}
      onMouseEnter={() => setHovered(true)}
      onMouseLeave={() => setHovered(false)}
      style={{
        display: 'flex',
        alignItems: 'center',
        gap: 5,
        background: hovered ? hoverBg : 'none',
        border: 'none',
        color,
        fontSize: 12,
        cursor: 'pointer',
        padding: '4px 8px',
        borderRadius: 5,
        opacity: hovered ? 1 : 0.55,
        transition: 'opacity 150ms ease, background 150ms ease',
        lineHeight: 1,
      }}
    >
      {icon}
      {label}
    </button>
  );
}

function PanelFooter({ onHide, onQuit }: { onHide: () => void; onQuit: () => void }) {
  return (
    <div style={{
      display: 'flex',
      justifyContent: 'space-between',
      padding: '6px 14px',
      borderTop: '1px solid rgba(255, 255, 255, 0.07)',
    }}>
      <FooterBtn
        onClick={onHide}
        color="#0071e3"
        hoverBg="rgba(0, 113, 227, 0.10)"
        icon={<EyeOffIcon />}
        label="Hide"
      />
      <FooterBtn
        onClick={onQuit}
        color="#f87171"
        hoverBg="rgba(248, 113, 113, 0.08)"
        icon={<PowerIcon />}
        label="Quit"
      />
    </div>
  );
}

export function SessionPanel({ sessions, onApprove, onAnswer, onJump, onQuit, onHide, highlightSessionId }: SessionPanelProps) {
  // Sort: WaitingApprove first, then WaitingAsk, then Running, then Idle
  const sorted = [...sessions].sort((a, b) => {
    const priority = { WaitingApprove: 0, WaitingAsk: 1, Running: 2, Idle: 3 };
    return (priority[a.status] ?? 4) - (priority[b.status] ?? 4);
  });

  if (sorted.length === 0) {
    return (
      <div className="panel">
        <div style={{ height: 77, display: 'flex', alignItems: 'center', justifyContent: 'center', color: 'rgba(255,255,255,0.30)', fontSize: 12, letterSpacing: '-0.1px' }}>
          No active Claude Code sessions
        </div>
        <PanelFooter onHide={onHide} onQuit={onQuit} />
      </div>
    );
  }

  return (
    <div className="panel">
      <div className="session-list">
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
      <PanelFooter onHide={onHide} onQuit={onQuit} />
    </div>
  );
}
