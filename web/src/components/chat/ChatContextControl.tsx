import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { Client, Page } from '../../lib/client';
import type { StreamEvent } from '../../lib/stream';
import { applyRun, loaded, unread, type Live } from '../../lib/talk';
import { jobUsage, type Run } from '../../lib/tasks';
import type { Watch } from '../app/useLiveData';
import { ContextPopover } from 'virtual:legos-design-system';

type Props = {
  api: Client;
  watch: Watch;
  kind: 'session' | 'agent';
  id: string;
  /** Resolved agent chat id (`ach_...`) when known; otherwise fetched from `/agents/{id}/chat`. */
  chatId?: string;
  /** Bumps when a reply completes so runs refresh even without an extra event. */
  refreshKey?: string;
};

/** Loads runs of a conversation (session or agent chat) and renders the compact Context popover pill. */
export function ChatContextControl({ api, watch, kind, id, chatId, refreshKey }: Props) {
  const [live, setLive] = useState<Live<Run>>(unread);
  const target = useRef({ kind, id, chatId });
  target.current = { kind, id, chatId };
  const prevTarget = useRef({ kind, id });
  const resolvedAgentChat = useRef<string | undefined>(chatId);
  if (chatId) resolvedAgentChat.current = chatId;

  const load = useCallback(() => {
    const { kind: k, id: targetId, chatId: knownChatId } = target.current;
    const runLoad = async () => {
      let path: string;
      if (k === 'session') {
        path = `/runs?session_id=${encodeURIComponent(targetId)}&chat_kind=session&limit=100`;
      } else {
        let resolved = knownChatId || resolvedAgentChat.current;
        if (!resolved) {
          const { data } = await api.request<{ id?: string }>(`/agents/${encodeURIComponent(targetId)}/chat`);
          resolved = data?.id;
          if (target.current.kind !== k || target.current.id !== targetId) return;
          if (resolved) resolvedAgentChat.current = resolved;
        }
        if (!resolved) return;
        path = `/runs?chat_id=${encodeURIComponent(resolved)}&chat_kind=agent_chat&limit=100`;
      }
      const { data, seq } = await api.request<Page<Run>>(path);
      if (target.current.kind !== k || target.current.id !== targetId) return;
      setLive((prev) => loaded(prev, data.items || [], seq, applyRun));
    };
    void runLoad().catch(() => undefined);
  }, [api]);

  useEffect(() => {
    if (prevTarget.current.kind !== kind || prevTarget.current.id !== id) {
      prevTarget.current = { kind, id };
      resolvedAgentChat.current = chatId;
      setLive(unread());
    }
    load();
  }, [kind, id, chatId, refreshKey, load]);

  useEffect(() => {
    const topic = kind === 'session' ? `session:${id}` : `agent:${id}`;
    return watch({
      topics: [topic],
      reload: load,
      event: (frame: StreamEvent) => {
        if (frame.type === 'message.completed' || frame.type === 'run.state_changed') load();
      },
    });
  }, [kind, id, watch, load]);

  const usage = useMemo(() => jobUsage(live.items || []), [live.items]);
  return <ContextPopover usage={usage} />;
}
