import { useEffect, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import { invoke } from '@tauri-apps/api/core';
import type { SessionState, PermissionSuggestion } from '../types';

export function useSessions() {
  const [sessions, setSessions] = useState<SessionState[]>([]);

  useEffect(() => {
    // Load initial sessions
    invoke<SessionState[]>('get_sessions')
      .then(setSessions)
      .catch(console.error);

    // Subscribe to updates
    const unlistenPromise = listen<SessionState[]>('sessions-updated', (event) => {
      setSessions(event.payload);
    });

    return () => {
      unlistenPromise.then(fn => fn());
    };
  }, []);

  const respondToHook = async (
    session_id: string,
    decision: string,
    updatedPermissions?: PermissionSuggestion[],
    updatedInput?: Record<string, unknown>,
  ) => {
    // Tauri 2 expects camelCase arg names on the JS side
    await invoke('respond_to_hook', {
      sessionId: session_id,
      decision,
      updatedPermissions: updatedPermissions ?? null,
      updatedInput: updatedInput ?? null,
    });
  };

  const jumpToSession = async (session_id: string) => {
    await invoke('jump_to_session', { sessionId: session_id });
  };

  const resizeWindow = async (width: number, height: number) => {
    await invoke('resize_window', { width, height });
  };

  return { sessions, respondToHook, jumpToSession, resizeWindow };
}
