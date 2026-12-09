import { useCallback, useEffect, useState } from 'react';
import { Smartphone } from 'lucide-react';
import { errorText, type Client, type Schema } from '../lib/client';

type PairRequest = Schema['PairRequest'];

// Polling, not the node stream: App owns the only StreamClient; node events only bump refreshKey.
export function usePendingPairRequests(api: Client, canApprove: boolean, refreshKey = 0) {
  const [items, setItems] = useState<PairRequest[]>([]);
  const load = useCallback(() => api.request<{ items?: PairRequest[] }>('/pair-requests')
    .then(({ data }) => setItems(data.items || [])).catch(() => undefined), [api]);
  useEffect(() => {
    if (!canApprove) { setItems([]); return; }
    void load();
    const timer = setInterval(() => void load(), 5000);
    return () => clearInterval(timer);
  }, [canApprove, load, refreshKey]);
  return { items, reload: load, remove: (id: string) => setItems((list) => list.filter((item) => item.id !== id)) };
}

export function PairRequestPrompt({ api, items, onResolved, onFailed }: { api: Client; items: PairRequest[]; onResolved: (id: string) => void; onFailed: () => void }) {
  const [error, setError] = useState('');
  const [busy, setBusy] = useState('');

  async function decide(id: string, action: 'approve' | 'deny') {
    setBusy(id);
    setError('');
    try {
      await api.request(`/pair-requests/${id}/${action}`, 'POST');
      onResolved(id);
    } catch (reason) {
      setError(errorText(reason));
      onFailed();
    } finally {
      setBusy('');
    }
  }

  return <div className="grid gap-2" role="region" aria-live="polite" aria-label="Pending approvals">
    <h3 className="text-xs font-semibold text-[var(--ink-2)]">Pending approvals</h3>
    {error && <p role="alert" className="text-xs text-[var(--danger)]">{error}</p>}
    {!items.length && <p>No devices are waiting</p>}
    {items.map((item) => <section key={item.id} className="permission-card">
      <div className="permission-head">
        <span className="flex items-center gap-2 font-semibold"><Smartphone size={16} aria-hidden /> {item.device_name} wants to pair</span>
        <span className="permission-timer">{item.platform}</span>
      </div>
      <div className="pair-code" aria-label={`Code ${item.code.split('').join(' ')}`}>{item.code}</div>
      <p className="text-xs text-[var(--ink-2)]">Approve only if this code matches the one on the new device.</p>
      <div className="flex flex-wrap items-center gap-2">
        <button type="button" className="primary-button" disabled={busy === item.id} onClick={() => void decide(item.id, 'approve')}>Approve</button>
        <button type="button" className="ghost-button" disabled={busy === item.id} onClick={() => void decide(item.id, 'deny')}>Deny</button>
      </div>
    </section>)}
  </div>;
}
