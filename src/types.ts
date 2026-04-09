export type SessionStatus = 'Running' | 'Idle' | 'WaitingApprove' | 'WaitingAsk';

export interface PendingInfo {
  kind: 'approve' | 'ask';
  tool_name: string | null;
  description: string | null;
  question: string | null;
  options: string[];
}

export interface SessionState {
  session_id: string;
  pid: number;
  cwd: string;
  name: string;
  status: SessionStatus;
  current_tool: string | null;
  elapsed_secs: number;
  started_at: number;
  pending: PendingInfo | null;
}

// Status color mapping - single source of truth
export function getStatusColor(status: SessionStatus): string {
  switch (status) {
    case 'Running': return '#4ade80';      // Green - active
    case 'Idle': return '#60a5fa';         // Blue - standby
    case 'WaitingApprove': return '#fbbf24'; // Yellow - needs approval
    case 'WaitingAsk': return '#a78bfa';   // Purple - needs input
    default: return '#5a6688';             // Gray - unknown
  }
}

// Pill overall color based on sessions aggregate state
export function getPillColor(sessions: SessionState[]): string {
  if (sessions.some(s => s.status === 'WaitingApprove')) return '#fbbf24';
  if (sessions.some(s => s.status === 'WaitingAsk')) return '#a78bfa';
  if (sessions.some(s => s.status === 'Running')) return '#4ade80';
  if (sessions.length > 0 && sessions.every(s => s.status === 'Idle')) return '#60a5fa';
  return '#5a6688';
}
