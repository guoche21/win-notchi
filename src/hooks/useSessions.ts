import { useEffect, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import { invoke } from '@tauri-apps/api/core';
import type { SessionState } from '../types';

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

  const respondToHook = async (session_id: string, decision: string) => {
    await invoke('respond_to_hook', { session_id, decision });
  };

  const jumpToSession = async (session_id: string) => {
    await invoke('jump_to_session', { session_id });
  };

  const resizeWindow = async (width: number, height: number) => {
    await invoke('resize_window', { width, height });
  };

  return { sessions, respondToHook, jumpToSession, resizeWindow };
}
