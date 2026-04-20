import { useCallback, useEffect, useRef, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import { invoke } from '@tauri-apps/api/core';
import type { SessionState, PermissionSuggestion } from './types';
import { Pill } from './components/Pill';
import { SessionPanel } from './components/SessionPanel';
import { useSessions } from './hooks/useSessions';

const PILL_H = 52;
const PANEL_W = 580;
const ROW_H = 77;   // 76px header (height: 76px in CSS) + 1px border-bottom
const APPROVE_H = 180;         // content block + Allow once btn + Deny hint + margins
const SUGGESTION_BTN_H = 54;  // per suggestion button (two-line height + gap)
const ASK_H = 170;
const FOOTER_H = 33; // 1px borderTop + 6px pad + ~20px button + 6px pad

const CONTENT_FADE_MS = 150;   // content opacity transition — must match CSS

function calcPanelHeight(sessions: SessionState[]): number {
  let h = 0;
  for (const s of sessions) {
    h += ROW_H;
    if (s.status === 'WaitingApprove') {
      const suggCount = s.pending?.suggestions?.length ?? 0;
      h += APPROVE_H + suggCount * SUGGESTION_BTN_H;
    }
    if (s.status === 'WaitingAsk') h += ASK_H + (s.pending?.options.length ?? 0) * 40;
  }
  return Math.max(h, ROW_H) + FOOTER_H;
}

export default function App() {
  const { sessions, respondToHook, jumpToSession, resizeWindow } = useSessions();

  const [expanded, setExpanded] = useState(false);
  const [containerH, setContainerH] = useState(PILL_H);
  const [showPanel, setShowPanel] = useState(false);
  // Separate fade states for expand and collapse with different timing
  const [panelFadingIn, setPanelFadingIn] = useState(false);
  const [panelFadingOut, setPanelFadingOut] = useState(false);
  const [pillFadingIn, setPillFadingIn] = useState(false);
  const [pillFadingOut, setPillFadingOut] = useState(false);
  // Controls pill content visibility - true initially, false during expand, true after collapse
  const [pillVisible, setPillVisible] = useState(true);

  const [toast, setToast] = useState<string | null>(null);
  const collapseTimer = useRef<number | null>(null);
  // Tracks whether the previous sessions snapshot had pending sessions.
  // Used to detect the pending→resolved transition regardless of who resolved it
  // (panel button click OR user answering in the terminal).
  const prevHadPendingRef = useRef(false);
  // Always-fresh pending flag read at call time, not captured in closure.
  // Prevents stale-closure collapses from mouseLeave handlers and setTimeout callbacks.
  const hasPendingRef = useRef(false);
  const fadeTimer = useRef<number | null>(null);
  const resizeTimer = useRef<number | null>(null);
  const autoCollapseTimer = useRef<number | null>(null);
  const initialPeekDone = useRef(false);
  const panelRef = useRef<HTMLDivElement>(null);
  // Track which session just finished — show "Click to jump" hint for this session only
  const [justFinishedId, setJustFinishedId] = useState<string | null>(null);

  useEffect(() => {
    const unlistenPromise = listen('hooks-configured', () => {
      showToast('Hooks configured. Restart Claude Code sessions.');
    });
    return () => { unlistenPromise.then(fn => fn()); };
  }, []);

  const clearAllTimers = () => {
    if (collapseTimer.current) { clearTimeout(collapseTimer.current); collapseTimer.current = null; }
    if (fadeTimer.current) { clearTimeout(fadeTimer.current); fadeTimer.current = null; }
    if (resizeTimer.current) { clearTimeout(resizeTimer.current); resizeTimer.current = null; }
    if (autoCollapseTimer.current) { clearTimeout(autoCollapseTimer.current); autoCollapseTimer.current = null; }
  };

  // Expand: Container grows first (spring), then panel content fades in
  // Timeline: T+0 container expand starts -> T+200ms panel fades in
  const expand = useCallback(() => {
    clearAllTimers();
    // Already fully expanded — cancel any pending collapse, nothing else to do.
    // (resize is handled by ResizeObserver; re-running animations would flash the pill)
    if (expanded && showPanel) return;
    const h = calcPanelHeight(sessions);
    resizeWindow(PANEL_W, h).catch(console.error);
    setExpanded(true);
    setContainerH(h);

    // Phase 1: Start pill fading out immediately, hide when done
    setPillFadingOut(true);
    setPillVisible(false);

    // Set window shape to expanded
    invoke('set_window_shape', { expanded: true, height: h }).catch(console.error);

    // Phase 2: After pill fades, show panel and fade it in
    fadeTimer.current = window.setTimeout(() => {
      fadeTimer.current = null;
      setShowPanel(true);
      setPillFadingOut(false);
      setPanelFadingIn(true);

      // Clear panel fade-in animation flag after animation completes
      resizeTimer.current = window.setTimeout(() => {
        resizeTimer.current = null;
        setPanelFadingIn(false);
      }, 300);
    }, CONTENT_FADE_MS);
  }, [sessions, resizeWindow]);

  // Collapse (Reverse of expand): Panel fades out first, then container shrinks
  // Timeline: T+0 panel fade out starts -> T+200ms container shrink starts -> T+550ms done
  const scheduleCollapse = useCallback(() => {
    // Use ref instead of closure over sessions — the ref is always current even in
    // stale closures (mouseLeave handlers, setTimeout callbacks captured at old render).
    if (hasPendingRef.current) return;

    // Phase 1: Panel content fades out immediately (no delay)
    setJustFinishedId(null);
    setPanelFadingOut(true);

    // Phase 2: After panel fades (150ms), start container shrinking
    collapseTimer.current = window.setTimeout(() => {
      collapseTimer.current = null;
      setShowPanel(false);
      setPanelFadingOut(false);
      // Start container collapse animation (CSS handles width/height transition)
      setContainerH(PILL_H);
      setExpanded(false);

      // Phase 3: When container almost collapsed (~280ms of 350ms), fade in pill
      // This mirrors expand: container grows first, then content appears
      resizeTimer.current = window.setTimeout(() => {
        resizeTimer.current = null;
        setPillVisible(true);
        setPillFadingIn(true);

        // Final cleanup after pill fade-in completes
        window.setTimeout(() => {
          setPillFadingIn(false);
          invoke('set_window_shape', { expanded: false, height: PILL_H }).catch(console.error);
          resizeWindow(PANEL_W, PILL_H).catch(console.error);
        }, 200);
      }, 280); // 80% of 350ms collapse transition
    }, CONTENT_FADE_MS);
  }, [resizeWindow]);

  // ResizeObserver: drive window height from actual rendered panel height.
  // Replaces calcPanelHeight-based sessions effect — no JS constants needed.
  useEffect(() => {
    if (!expanded) return;
    const el = panelRef.current;
    if (!el) return;
    const observer = new ResizeObserver(entries => {
      const h = Math.round(entries[0].contentRect.height);
      if (h === 0) return;
      setContainerH(h);
      resizeWindow(PANEL_W, h).catch(console.error);
      invoke('set_window_shape', { expanded: true, height: h }).catch(console.error);
    });
    observer.observe(el);
    return () => observer.disconnect();
  }, [expanded, resizeWindow]);

  // Auto-expand when there are pending sessions (both Approve and Ask)
  useEffect(() => {
    const hasPending = sessions.some(
      s => s.status === 'WaitingApprove' || s.status === 'WaitingAsk'
    );
    if (hasPending && !expanded) expand();
  }, [sessions, expand]);

  // Auto-collapse when pending sessions resolve — works whether the user clicked
  // a panel button OR answered in the terminal.
  // Reads sessions AFTER the update lands, so the hasPending guard in
  // scheduleCollapse always sees the correct (cleared) state.
  useEffect(() => {
    const hasPending = sessions.some(
      s => s.status === 'WaitingApprove' || s.status === 'WaitingAsk'
    );
    const justResolved = prevHadPendingRef.current && !hasPending;
    prevHadPendingRef.current = hasPending;
    hasPendingRef.current = hasPending;  // Keep ref in sync for stale-closure protection

    if (justResolved && expanded) {
      scheduleCollapse();
    }
  }, [sessions, expanded, scheduleCollapse]);

  // Initial peek: on first session detection, wait 2s in pill, expand for 4s, then collapse
  useEffect(() => {
    if (sessions.length === 0 || initialPeekDone.current) return;
    initialPeekDone.current = true;

    autoCollapseTimer.current = window.setTimeout(() => {
      autoCollapseTimer.current = null;
      expand();
      autoCollapseTimer.current = window.setTimeout(() => {
        autoCollapseTimer.current = null;
        scheduleCollapse();
      }, 4000);
    }, 2000);
  }, [sessions, expand, scheduleCollapse]);

  // Auto-expand when Claude finishes; collapse after 10s if user never hovered
  useEffect(() => {
    const unlistenPromise = listen<string>('session-finished', (event) => {
      if (!expanded) expand();
      // Mark this session as just finished — show "Click to jump" hint
      setJustFinishedId(event.payload);
      // Auto-collapse after 10s if user never interacted
      autoCollapseTimer.current = window.setTimeout(() => {
        autoCollapseTimer.current = null;
        scheduleCollapse();
      }, 10000);
    });
    return () => { unlistenPromise.then(fn => fn()); };
  }, [expanded, expand, scheduleCollapse]);

  const showToast = (msg: string) => {
    setToast(msg);
    setTimeout(() => setToast(null), 4000);
  };

  const handleApprove = async (session_id: string, decision: string, updatedPermissions?: PermissionSuggestion[]) => {
    await respondToHook(session_id, decision, updatedPermissions)
      .catch((e) => showToast(`Approve failed: ${e}`));
    scheduleCollapse();
  };

  const handleAnswer = async (session_id: string, updatedInput: Record<string, unknown> | null) => {
    if (updatedInput) {
      // User selected an option in the UI — return updatedInput with answers
      await respondToHook(session_id, 'allow', undefined, updatedInput).catch(console.error);
    } else {
      // Terminal fallback — jump to session first so user can answer there,
      // then unblock the hook and collapse the panel
      await jumpToSession(session_id).catch((e) => showToast(`Jump failed: ${e}`));
      await respondToHook(session_id, 'allow').catch(console.error);
    }
    scheduleCollapse();
  };

  const handleJump = async (session_id: string) => {
    await jumpToSession(session_id).catch((e) => showToast(`Jump failed: ${e}`));
  };

  const handleQuit = () => {
    invoke('quit_app').catch(console.error);
  };

  const handleHide = () => {
    invoke('hide_window').catch(console.error);
  };

  // CSS variable for expanded panel height
  const containerStyle = expanded ? { '--panel-height': `${containerH}px` } as React.CSSProperties : undefined;

  return (
    <div style={{ width: '100%', height: '100%', display: 'flex', flexDirection: 'column', alignItems: 'center' }}>
      <div
        className={`content-container${expanded ? ' expanded' : ''}`}
        style={containerStyle}
        onMouseEnter={expand}
        onMouseLeave={scheduleCollapse}
      >
        <div className="content-inner">
          <div className={`content-view panel-view${panelFadingIn ? ' entering' : ''}${panelFadingOut ? ' exiting' : ''}${!showPanel ? ' hidden' : ''}`}
               style={{ position: showPanel ? 'relative' : 'absolute', width: '100%' }}>
            <div ref={panelRef} style={{ width: '100%' }}>
              <SessionPanel
                sessions={sessions}
                onApprove={handleApprove}
                onAnswer={handleAnswer}
                onJump={handleJump}
                onQuit={handleQuit}
                onHide={handleHide}
                highlightSessionId={justFinishedId}
              />
            </div>
          </div>
          <div className={`content-view pill-view${pillFadingIn ? ' entering' : ''}${pillFadingOut ? ' exiting' : ''}${showPanel || !pillVisible ? ' hidden' : ''}`}
               style={{ position: showPanel ? 'absolute' : 'relative', width: '280px' }}>
            <Pill sessions={sessions} onExpand={expand} />
          </div>
        </div>
      </div>
      {toast && <div className="toast">{toast}</div>}
    </div>
  );
}
