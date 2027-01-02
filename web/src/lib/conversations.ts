import type { Worktree } from './code';
import type { Schema } from './client';
import type { operations } from './schema';

export type BranchList = operations['listLocalBranches']['responses'][200]['content']['application/json'];
export type SessionTarget = { spaceId: string; sourceId?: string; branch?: string; worktreeId?: string; agentId?: string };

export const isStarterEngine = (engine: Schema['Engine']) => ['claude', 'codex', 'antigravity'].includes(engine.key || '');
export const isCustomAgent = (agent: Schema['Agent']) => !agent.implicit_engine;
export const isVisibleAgent = (agent: Schema['Agent']) => isCustomAgent(agent) || Boolean(agent.character);
export const agentDisplayName = (agent: Schema['Agent'] | undefined, engines: Schema['Engine'][]) => {
  const engine = agent?.implicit_engine && !agent.character ? engines.find((item) => item.id === agent.implicit_engine || item.key === agent.implicit_engine) : undefined;
  return engine?.name || agent?.name;
};

export type Message = Schema['Message'] | Schema['AgentChatMessage'];
export type ConversationTab = {
  key: string;
  label: string;
  kind: 'agent' | 'session';
  id: string;
  agentId?: string;
  spaceId?: string;
};

export type CodeTab = {
  key: string;
  label: string;
  id: string;
  origin?: string;
  spaceId?: string;
  worktree: Worktree;
} & ({ kind: 'file'; path: string; line?: number } | { kind: 'diff'; goalId: string });

export type Tab =
  | ConversationTab
  | CodeTab
  | { kind: 'terminal'; id: string; key: string; label: string }
  | { kind: 'task'; id: string; key: string; label: string; spaceId?: string; jobId?: string; from?: 'tasks' | 'board' }
  | { kind: 'new'; id: 'new'; key: string; label: string; target: SessionTarget };
export function isConversationTab(tab?: Tab): tab is ConversationTab {
  return tab?.kind === 'agent' || tab?.kind === 'session';
}
export function isCodeTab(tab?: Tab): tab is CodeTab {
  return tab?.kind === 'file' || tab?.kind === 'diff';
}

export function endpoint(tab: ConversationTab) {
  switch (tab.kind) {
    case 'agent': return `/agents/${tab.id}/chat/messages`;
    case 'session': return `/sessions/${tab.id}/messages`;
  }
}

export function topic(tab: ConversationTab) {
  return tab.kind === 'session' ? tab.key : `${tab.kind}:${tab.id}`;
}

export const quotesOf = (message: Message) => message.parts.flatMap(({ type, text, message_id }) => type === 'quote' && text ? [{ ...(message_id ? { message_id } : {}), text }] : []);

export function mergeMessage(messages: Message[], incoming: Message) {
  return [...messages.filter(({ id }) => id !== incoming.id), incoming].sort((a, b) => a.seq - b.seq);
}

export function applyDelta(messages: Message[], delta: {
  message_id: string;
  part_index: number;
  append?: string;
  type?: Schema['MessagePart']['type'];
  part?: Schema['MessagePart'];
}) {
  return messages.map((message) => {
    if (message.id !== delta.message_id) return message;
    const parts = message.parts.slice();
    const previous = parts[delta.part_index];
    parts[delta.part_index] = delta.part || {
      type: delta.type || previous?.type || 'text',
      text: (previous?.text || '') + (delta.append || ''),
    };
    return { ...message, parts };
  });
}

export function shortTime(iso?: string): string {
  if (!iso) return '';
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return '';
  return date.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
}

export type MessageChrome = {
  kind: 'user' | 'agent' | 'system-card' | 'system-event';
  showHeader: boolean;
  label: string;
};

/** How a chat message renders its header and container. System messages never show a "Legos" header. */
export function messageChrome(message: Message, agentName?: string): MessageChrome {
  if (message.author.kind === 'user') return { kind: 'user', showHeader: false, label: 'You' };
  if (message.author.kind === 'agent' || agentName) {
    return { kind: 'agent', showHeader: true, label: agentName || 'Agent' };
  }
  const hasCard = message.parts.some((part) => part.type === 'card');
  return { kind: hasCard ? 'system-card' : 'system-event', showHeader: false, label: '' };
}

/** Legacy system handoff messages carried synthetic lead text before the card; agent messages keep their own words. */
export function hideHandoffLead(message: Message, index: number, archived: boolean): boolean {
  return !archived
    && message.author.kind === 'system'
    && message.parts[index]?.type === 'text'
    && message.parts[index + 1]?.card === 'handoff';
}
