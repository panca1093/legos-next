import { useCallback, useEffect, useMemo, useState } from 'react';
import { type AgentFileTab } from '../agents/AgentFiles';
import { type Schema } from '../../lib/client';
import { type SessionTarget, type Tab } from '../../lib/conversations';
import { useWorkspace, type WorktreeEntry } from './useWorkspace';
import type { RefObject, Dispatch, SetStateAction } from 'react';

export type StudioTab = Tab | AgentFileTab;
export const terminalTab = { kind: 'terminal', id: 'terminal', key: 'terminal', label: 'Terminal' } as const;
function newSessionTab(target: SessionTarget): Extract<Tab, { kind: 'new' }> {
  return { kind: 'new', id: 'new', key: `new:${crypto.randomUUID()}`, label: 'New session', target };
}

export function useScopedTabs(tabs: StudioTab[], activeTab: StudioTab | undefined, sessions: Schema['SessionSummary'][], worktrees: WorktreeEntry[]) {
  const [tabScope, setTabScope] = useState('direct');
  const scopeOf = useCallback((item: StudioTab): string | null => {
    if (item.kind === 'terminal') return null;
    if (item.kind === 'new') return item.target.spaceId;
    if (item.kind === 'agent' || item.kind === 'agentfile') return 'direct';
    if (item.kind === 'session') return item.spaceId || sessions.find((s) => s.id === item.id)?.space_id || null;
    return item.spaceId || worktrees.find((w) => w.worktree.id === item.id)?.spaceId || null;
  }, [sessions, worktrees]);
  const activeTabScope = activeTab ? scopeOf(activeTab) : null;
  useEffect(() => {
    if (activeTabScope) setTabScope(activeTabScope);
  }, [activeTabScope]);
  const visibleTabs = useMemo(() => tabs.filter((item) => {
    const scope = scopeOf(item);
    return scope === null || scope === (activeTabScope || tabScope);
  }), [tabs, scopeOf, tabScope, activeTabScope]);

  return { tabScope, setTabScope, scopeOf, activeTabScope, visibleTabs };
}

type Deps = Pick<ReturnType<typeof useWorkspace>, 'sessions' | 'worktrees' | 'trees' | 'deferredClose' | 'rememberDeferredClose' | 'historyWrites' | 'setSessionInHistory'> & Pick<ReturnType<typeof useScopedTabs>, 'scopeOf' | 'setTabScope'> & {
  tabs: StudioTab[];
  setTabs: Dispatch<SetStateAction<StudioTab[]>>;
  active: string;
  setActive: Dispatch<SetStateAction<string>>;
  tabRef: RefObject<StudioTab | undefined>;
  lastNonTerminal: RefObject<string>;
  back: string[];
  setBack: Dispatch<SetStateAction<string[]>>;
  forward: string[];
  setForward: Dispatch<SetStateAction<string[]>>;
  setView: (view: 'sessions') => void;
  setActivity: (open: boolean) => void;
  needsSessions: Set<string>;
  conversationKey: string | undefined;
  busy: boolean;
};

export function tabActions({ sessions, worktrees, trees, rememberDeferredClose, historyWrites, setSessionInHistory, scopeOf, setTabScope,
  tabs, setTabs, active, setActive, tabRef, lastNonTerminal, back, setBack, forward, setForward, setView, setActivity, needsSessions, conversationKey, busy }: Deps) {
  function openNewSession(target: SessionTarget) {
    setView('sessions');
    const existing = tabs.find((item) => item.kind === 'new' && item.target.spaceId === target.spaceId
      && item.target.sourceId === target.sourceId && item.target.branch === target.branch && item.target.worktreeId === target.worktreeId && item.target.agentId === target.agentId);
    open(existing ?? newSessionTab(target));
  }

  function open(next: StudioTab | null) {
    if (!next) return;
    setActivity(false);
    if (next.kind === 'session') {
      const targetSession = sessions.find((s) => s.id === next.id);
      if (targetSession?.worktree_id && !worktrees.some((w) => w.worktree.id === targetSession.worktree_id)) return;
      rememberDeferredClose(next.id, false);
      if (targetSession?.in_history) {
        const selected = tabRef.current?.key;
        void setSessionInHistory(next.id, false).then((confirmed) => {
          if (confirmed && selected === tabRef.current?.key) activate(next);
        });
        return;
      }
      if (historyWrites.current.get(next.id)?.flag) void setSessionInHistory(next.id, false);
    }
    activate(next);
  }

  function activate(next: StudioTab) {
    const scope = scopeOf(next);
    if (scope) setTabScope(scope);
    if (next.key === active) return;
    setTabs((items) => items.some((item) => item.key === next.key) ? next.kind === 'file' ? items.map((item) => item.key === next.key ? next : item) : items : [...items, next]);
    if (active) setBack((items) => [...items, active]);
    setForward([]);
    setActive(next.key);
  }

  function handleSessionCreated(draftKey: string, next: Tab) {
    setTabs((items) => {
      const withoutDraft = items.filter((item) => item.key !== draftKey);
      return withoutDraft.some((item) => item.key === next.key) ? withoutDraft : [...withoutDraft, next];
    });
    setActive((key) => key === draftKey ? next.key : key);
  }

  function navigate(direction: 'back' | 'forward') {
    const [stack, setStack, setOther] = direction === 'back' ? [back, setBack, setForward] as const : [forward, setForward, setBack] as const;
    const available = stack.filter((key) => tabs.some((item) => item.key === key));
    const target = available.pop();
    setStack(available);
    if (!target) return;
    if (active) setOther((items) => [...items, active]);
    setActivity(false);
    setActive(target);
  }

  function close(key: string) {
    const closing = tabs.find((item) => item.key === key);
    if (closing?.kind === 'session') {
      const sess = sessions.find((s) => s.id === closing.id);
      const live = Boolean(sess?.busy || needsSessions.has(closing.id) || (conversationKey === closing.key && busy));
      if (live) {
        rememberDeferredClose(closing.id, true);
      } else {
        void setSessionInHistory(closing.id, true);
      }
    }
    const scope = closing ? scopeOf(closing) : null;
    const next = tabs.filter((item) => item.key !== key);
    if (key === lastNonTerminal.current) lastNonTerminal.current = next.filter((item) => item.kind !== 'terminal').at(-1)?.key || '';
    const previous = closing?.kind === 'agentfile' && key === active
      ? [...back].reverse().find((item) => next.some((entry) => entry.key === item)) : undefined;
    if (previous) {
      setTabs(next);
      setActive(previous);
      return;
    }
    if (key !== active) {
      setTabs(next);
      return;
    }
    const sameScope = next.filter((item) => scopeOf(item) === scope).at(-1);
    if (sameScope) {
      setTabs(next);
      setActive(sameScope.key);
      return;
    }
    const spaceScope = scope && scope !== 'direct' ? scope : undefined;
    const spaceId = spaceScope || trees[0]?.space?.id;
    const fallback = (!spaceScope && next.filter((item) => scopeOf(item) === null).at(-1))
      || (spaceId && (next.find((item) => item.kind === 'new' && item.target.spaceId === spaceId)
        ?? newSessionTab({ spaceId })));
    setTabs(fallback && !next.includes(fallback) ? [...next, fallback] : next);
    setActive(fallback ? fallback.key : '');
  }
  return { openNewSession, open, handleSessionCreated, navigate, close };
}
