import { useCallback, useEffect, useRef, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import type { SessionState } from './types';
import { Pill } from './components/Pill';
import { SessionPanel } from './components/SessionPanel';
import { useSessions } from './hooks/useSessions';

const PILL_W = 200;
const PILL_H = 36;
const PANEL_W = 460;
const ROW_H = 52;  // approx height per session row (no pending)
const APPROVE_H = 110; // extra height for approve block
const ASK_H = 120;    // extra height per ask block

function calcPanelHeight(sessions: SessionState[]): number {
  let h = 0;
  for (const s of sessions) {
    h += ROW_H;
    if (s.status === 'WaitingApprove') h += APPROVE_H;
    if (s.status === 'WaitingAsk') h += ASK_H + (s.pending?.options.length ?? 0) * 32;
  }
  return Math.max(h, 52); // at least one row height
}

export default function App() {
  const { sessions, respondToHook, jumpToSession, resizeWindow } = useSessions();
  const [expanded, setExpanded] = useState(false);
  const [toast, setToast] = useState<string | null>(null);
  const collapseTimer = useRef<number | null>(null);

  // Listen for hooks-configured event
  useEffect(() => {
    const unlistenPromise = listen('hooks-configured', () => {
      showToast('Hooks configured. Restart Claude Code sessions.');
    });
    return () => { unlistenPromise.then(fn => fn()); };
  }, []);

  const expand = useCallback(() => {
    if (collapseTimer.current) {
      clearTimeout(collapseTimer.current);
      collapseTimer.current = null;
    }
    setExpanded(true);
    const h = calcPanelHeight(sessions);
    resizeWindow(PANEL_W, h).catch(console.error);
  }, [sessions, resizeWindow]);

  // Auto-expand when there are pending sessions
  useEffect(() => {
    const hasPending = sessions.some(
      s => s.status === 'WaitingApprove' || s.status === 'WaitingAsk'
    );
    if (hasPending && !expanded) {
      expand();
    }
  }, [sessions, expand]);

  const scheduleCollapse = useCallback(() => {
    // Don't collapse if there are pending actions
    const hasPending = sessions.some(
      s => s.status === 'WaitingApprove' || s.status === 'WaitingAsk'
    );
    if (hasPending) return;

    collapseTimer.current = window.setTimeout(() => {
      setExpanded(false);
      resizeWindow(PILL_W, PILL_H).catch(console.error);
    }, 400);
  }, [sessions, resizeWindow]);

  const showToast = (msg: string) => {
    setToast(msg);
    setTimeout(() => setToast(null), 4000);
  };

  const handleApprove = async (session_id: string, decision: string) => {
    await respondToHook(session_id, decision).catch(console.error);
  };

  const handleAnswer = async (session_id: string, answer: string) => {
    await respondToHook(session_id, answer).catch(console.error);
  };

  const handleJump = async (session_id: string) => {
    await jumpToSession(session_id).catch((e) => showToast(`Jump failed: ${e}`));
  };

  return (
    <div
      style={{ width: '100%', height: '100%', display: 'flex', flexDirection: 'column' }}
      onMouseEnter={expand}
      onMouseLeave={scheduleCollapse}
    >
      {!expanded ? (
        <Pill sessions={sessions} onExpand={expand} />
      ) : (
        <SessionPanel
          sessions={sessions}
          onApprove={handleApprove}
          onAnswer={handleAnswer}
          onJump={handleJump}
        />
      )}
      {toast && <div className="toast">{toast}</div>}
    </div>
  );
}
