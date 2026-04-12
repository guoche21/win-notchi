export type SessionStatus = 'Running' | 'Idle' | 'WaitingApprove' | 'WaitingAsk';

/** Raw permission suggestion from Claude Code PermissionRequest payload. */
export interface PermissionSuggestion {
  type: string;
  rules?: Array<{ toolName?: string; ruleContent?: string }>;
  behavior?: string;
  destination?: string;
  mode?: string;
  directories?: string[];
}

/** An option within an AskUserQuestion question. */
export interface QuestionOption {
  label: string;
  description?: string;
}

/** A single question from AskUserQuestion tool_input.questions. */
export interface QuestionItem {
  question: string;
  header?: string;
  options: QuestionOption[];
  multiSelect?: boolean;
}

export interface PendingInfo {
  kind: 'approve' | 'ask';
  tool_name: string | null;
  description: string | null;
  question: string | null;
  options: string[];
  suggestions?: PermissionSuggestion[] | null;
  /** Raw questions array from AskUserQuestion tool_input (for interactive rendering). */
  questions_payload?: QuestionItem[] | null;
}

/** Build the updatedInput object to return to Claude Code with answers filled in. */
export function buildUpdatedInput(
  questionsPayload: QuestionItem[],
  answers: Record<string, string>,
): Record<string, unknown> {
  return { questions: questionsPayload, answers };
}

/** Primary action word derived from the suggestion's behavior field. */
export function getSuggestionPrimary(s: PermissionSuggestion): string {
  switch (s.behavior) {
    case 'allow': return 'Allow';
    case 'deny': return 'Deny';
    case 'ask': return 'Ask';
    default:
      if (s.type === 'removeRules' || s.type === 'removeDirectories') return 'Remove';
      return 'Apply';
  }
}

/** Secondary description: what this suggestion applies to. */
export function getSuggestionSecondary(s: PermissionSuggestion): string {
  const dest = fmtDest(s.destination);
  switch (s.type) {
    case 'addRules':
    case 'replaceRules': {
      const rule = s.rules?.length === 1 ? fmtRule(s.rules[0]) : `${s.rules?.length ?? 0} rules`;
      return `${rule} · ${dest}`;
    }
    case 'removeRules': {
      const rule = s.rules?.length === 1 ? fmtRule(s.rules[0]) : `${s.rules?.length ?? 0} rules`;
      return `${rule} · ${dest}`;
    }
    case 'setMode':
      return fmtModeDetail(s.mode, dest);
    case 'addDirectories': {
      const d = s.directories ?? [];
      return `${d.length === 1 ? d[0] : `${d.length} dirs`} · ${dest}`;
    }
    case 'removeDirectories': {
      const d = s.directories ?? [];
      return `${d.length === 1 ? d[0] : `${d.length} dirs`} · ${dest}`;
    }
    default:
      return dest ?? '';
  }
}

function fmtModeDetail(mode?: string, dest?: string): string {
  switch (mode) {
    case 'acceptEdits': return `All edits · ${dest}`;
    case 'bypassPermissions': return `Bypass all permissions · ${dest}`;
    case 'autoApprove': return `Auto-approve all · ${dest}`;
    default: return `${mode} · ${dest}`;
  }
}

function fmtDest(d?: string): string {
  switch (d) {
    case 'session': return 'this session';
    case 'localSettings': return 'local settings';
    case 'projectSettings': return 'project settings';
    case 'userSettings': return 'user settings';
    default: return d ?? 'settings';
  }
}

function fmtRule(r: { toolName?: string; ruleContent?: string }): string {
  if (r.toolName && r.ruleContent) {
    const c = r.ruleContent.length > 40 ? r.ruleContent.slice(0, 37) + '...' : r.ruleContent;
    return `${r.toolName}: ${c}`;
  }
  return r.toolName ?? r.ruleContent ?? 'rule';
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
