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

// Status color mapping - single source of truth (Apple system colors)
export function getStatusColor(status: SessionStatus): string {
  switch (status) {
    case 'Running': return '#30d158';        // Apple green - active
    case 'Idle': return '#8e8e93';           // Apple gray - standby
    case 'WaitingApprove': return '#ff9f0a'; // Apple orange - needs approval
    case 'WaitingAsk': return '#bf5af2';     // Apple purple - needs input
    default: return '#48484a';               // Dark gray - unknown
  }
}

// Pill overall color based on sessions aggregate state
export function getPillColor(sessions: SessionState[]): string {
  if (sessions.some(s => s.status === 'WaitingApprove')) return '#ff9f0a';
  if (sessions.some(s => s.status === 'WaitingAsk')) return '#bf5af2';
  if (sessions.some(s => s.status === 'Running')) return 'rgba(255,255,255,0.80)';
  if (sessions.length > 0 && sessions.every(s => s.status === 'Idle')) return 'rgba(255,255,255,0.45)';
  return 'rgba(255,255,255,0.30)';
}
