import { useCallback, useEffect, useState } from 'react';
import { Smartphone } from 'lucide-react';
import { Button } from 'virtual:legos-design-system';
import { ApprovalCard } from '../ui/ApprovalCard';
import { errorText, morphed, type Client, type Schema } from '../../lib/client';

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

function Expiry({ until }: { until?: string }) {
  const [now, setNow] = useState(Date.now());
  useEffect(() => { const timer = setInterval(() => setNow(Date.now()), 1000); return () => clearInterval(timer); }, []);
  if (!until) return <>pending</>;
  const seconds = Math.max(0, Math.ceil((Date.parse(until) - now) / 1000));
  return <>expires in {Math.floor(seconds / 60)}:{String(seconds % 60).padStart(2, '0')}</>;
}

export function PairRequestPrompt({ api, items, onResolved, onFailed }: { api: Client; items: PairRequest[]; onResolved: (id: string) => void; onFailed: () => void }) {
  const [error, setError] = useState('');
  const [busy, setBusy] = useState<{ id: string; action: 'approve' | 'deny' }>();

  async function decide(id: string, action: 'approve' | 'deny') {
    setBusy({ id, action });
    setError('');
    try {
      await morphed();
      await api.request(`/pair-requests/${id}/${action}`, 'POST');
      onResolved(id);
    } catch (reason) {
      setError(errorText(reason));
      onFailed();
    } finally {
      setBusy(undefined);
    }
  }

  return <div className="grid gap-2" role="region" aria-live="polite" aria-label="Pending approvals">
    <h3 className="text-label font-semibold text-[var(--ink-2)]">Pending approvals</h3>
    {error && <p role="alert" className="text-label text-[var(--danger)]">{error}</p>}
    {!items.length && <p>No devices are waiting</p>}
    {items.map((item) => <ApprovalCard key={item.id} title="Approve new device"
      aside={<span className="permission-agent"><span className="permission-agent-tile"><Smartphone size={12} aria-hidden /></span>{item.device_name}</span>}
      actions={<>
        <Button variant="accent" size="sm" icon="check" busy={busy?.id === item.id && busy.action === 'approve'} disabled={busy?.id === item.id && busy.action !== 'approve'} onClick={() => void decide(item.id, 'approve')}>Approve</Button>
        <Button className="ml-auto" size="sm" icon="x" busy={busy?.id === item.id && busy.action === 'deny'} disabled={busy?.id === item.id && busy.action !== 'deny'} onClick={() => void decide(item.id, 'deny')}>Deny</Button>
      </>}>
      <code className="permission-command" aria-label={`Code ${item.code.split('').join(' ')}`}><b>Code</b> <span className="pair-code">{item.code}</span></code>
      <p className="text-label text-[var(--ink-2)]">Approve only if this code matches the one on the new device.</p>
      <span className="permission-meta">{item.platform} · <Expiry until={item.expires_at} /></span>
    </ApprovalCard>)}
  </div>;
}
