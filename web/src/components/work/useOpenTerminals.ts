import { useCallback, useEffect, useRef, useState } from 'react';
import type { Client } from '../../lib/client';
import type { OpenTerminal } from '../../lib/terminals';

export type OpenTerminals = { items: OpenTerminal[]; loaded: boolean; refresh: () => Promise<void> };

/** The running terminals of the node. A new `cause` reads them again; while `watched`, commands are looked up too. */
export function useOpenTerminals(api: Client, enabled: boolean, cause: string, watched: boolean): OpenTerminals {
  const [items, setItems] = useState<OpenTerminal[]>([]);
  const [loaded, setLoaded] = useState(false);
  const request = useRef(0);
  const refresh = useCallback(async () => {
    const mine = ++request.current;
    const answer = enabled ? await api.request<{ items: OpenTerminal[] }>('/terminals').catch(() => undefined) : undefined;
    if (mine !== request.current) return;
    if (answer || !enabled) setItems((answer?.data.items ?? []).filter(({ state }) => state === 'running'));
    setLoaded((before) => enabled && (before || Boolean(answer)));
  }, [api, enabled]);
  useEffect(() => { void refresh(); }, [refresh, cause]);
  useEffect(() => {
    if (!enabled || !watched) return;
    void refresh();
    const timer = window.setInterval(() => void refresh(), 3_000);
    return () => window.clearInterval(timer);
  }, [enabled, watched, refresh]);
  return { items, loaded, refresh };
}
