import { useCallback, useEffect, useState } from 'react';
import { Smartphone } from 'lucide-react';
import { errorText, type Client, type Schema } from '../lib/client';

export function PairRequestPrompt({ api, canApprove, refreshKey = 0 }: { api: Client; canApprove: boolean; refreshKey?: number }) {
  const [items, setItems] = useState<Schema['PairRequest'][]>([]);
  const [error, setError] = useState('');
  const [busy, setBusy] = useState('');

  const load = useCallback(() => api.request<{ items?: Schema['PairRequest'][] }>('/pair-requests')
    .then(({ data }) => setItems(data.items || [])).catch(() => undefined), [api]);

  // Polling, not the node stream: App owns the only StreamClient and this component gets no handle to it.
  useEffect(() => {
    if (!canApprove) { setItems([]); return; }
    void load();
    const timer = setInterval(() => void load(), 5000);
    return () => clearInterval(timer);
  }, [canApprove, load, refreshKey]);

  async function decide(id: string, action: 'approve' | 'deny') {
    setBusy(id);
    setError('');
    try {
      await api.request(`/pair-requests/${id}/${action}`, 'POST');
      setItems((list) => list.filter((item) => item.id !== id));
    } catch (reason) {
      setError(errorText(reason));
      void load();
    } finally {
      setBusy('');
    }
  }

  if (!canApprove || !items.length) return null;
  return <div className="pair-requests grid gap-2" role="region" aria-live="polite" aria-label="Device approval requests">
    {error && <p role="alert" className="text-xs text-[var(--danger)]">{error}</p>}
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
