import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { Client, Page } from '../../lib/client';
import type { StreamEvent } from '../../lib/stream';
import { applyRun, loaded, unread, type Live } from '../../lib/talk';
import { jobUsage, type Run } from '../../lib/tasks';
import type { Watch } from '../app/useLiveData';
import { ContextPopover } from '../ui/ContextPopover';

type Props = {
  api: Client;
  watch: Watch;
  kind: 'session' | 'agent';
  id: string;
  /** Bumps when a reply completes so runs refresh even without an extra event. */
  refreshKey?: string;
};

/** Loads runs of a conversation (session or agent chat) and renders the compact Context popover pill. */
export function ChatContextControl({ api, watch, kind, id, refreshKey }: Props) {
  const [live, setLive] = useState<Live<Run>>(unread);
  const target = useRef({ kind, id });
  target.current = { kind, id };

  const load = useCallback(() => {
    const { kind: k, id: targetId } = target.current;
    const path = k === 'session'
      ? `/runs?session_id=${encodeURIComponent(targetId)}&limit=100`
      : `/runs?agent_id=${encodeURIComponent(targetId)}&limit=100`;
    void api.request<Page<Run>>(path).then(({ data, seq }) => {
      const items = (data.items || []).filter((run) => k === 'session' ? run.session_id === targetId : run.chat_kind === 'agent_chat' && run.chat_id === targetId);
      setLive((prev) => loaded(prev, items, seq, applyRun));
    }).catch(() => undefined);
  }, [api]);

  useEffect(() => {
    setLive(unread());
    load();
  }, [kind, id, load]);

  useEffect(() => {
    if (refreshKey) load();
  }, [refreshKey, load]);

  useEffect(() => {
    const topic = kind === 'session' ? `session:${id}` : `agent:${id}`;
    return watch({
      topics: [topic],
      reload: load,
      event: (frame: StreamEvent) => {
        if (frame.type === 'run.state_changed') load();
      },
    });
  }, [kind, id, watch, load]);

  const usage = useMemo(() => jobUsage(live.items || []), [live.items]);
  return <ContextPopover usage={usage} />;
}
