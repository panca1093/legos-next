import { useEffect, useRef, useState, type FormEvent } from 'react';
import { X } from 'lucide-react';
import { errorText, type Client, type Schema } from '../lib/client';

export type BudgetTarget = { scope: 'workspace' | 'space' | 'agent'; scope_id: string; name: string };
export const workspaceBudget: BudgetTarget = { scope: 'workspace', scope_id: 'workspace', name: 'Workspace' };

export function usd(value: number | string | null | undefined) {
  return value == null ? '—' : new Intl.NumberFormat('en-US', { style: 'currency', currency: 'USD',
    maximumFractionDigits: Number(value) !== 0 && Math.abs(Number(value)) < 0.01 ? 6 : 2 }).format(Number(value));
}

export function SpendMeter({ label, spent, limit }: { label: string; spent: number; limit: number }) {
  const percent = limit === 0 ? 100 : Math.round(spent / limit * 100);
  return <div className="home-meter" role="meter" aria-label={label} aria-valuemin={0} aria-valuemax={100}
    aria-valuenow={Math.min(100, percent)} aria-valuetext={`${percent}% used`} data-warn={percent >= 80}>
    <span style={{ width: `${Math.min(100, percent)}%` }} />
  </div>;
}

export function BudgetEditor({ api, target, onClose, onSaved }: {
  api: Client; target: BudgetTarget; onClose: () => void; onSaved: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [etag, setEtag] = useState('');
  const [cap, setCap] = useState('');
  const [tokens, setTokens] = useState('');
  const [month, setMonth] = useState<Schema['Spend']['month']>();
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState('');
  const workspace = target.scope === 'workspace';
  const path = workspace ? '/workspace/settings' : `/${target.scope}s/${target.scope_id}`;
  const field = workspace ? 'monthly_spend_limit_usd' : 'budget_monthly_usd';

  useEffect(() => {
    dialog.current?.showModal();
    let active = true;
    api.request<Schema['WorkspaceSettings'] & { budget_monthly_usd?: number | string | null }>(path).then(({ data, etag }) => {
      if (!active) return;
      setEtag(etag || '');
      setCap(String(data[field] ?? ''));
      setTokens(String(data.token_budget ?? ''));
      setMonth(data.spend?.month);
    }).catch((error) => { if (active) setError(errorText(error)); });
    return () => { active = false; };
  }, [api, field, path]);

  async function save(event: FormEvent) {
    event.preventDefault();
    setSaving(true);
    setError('');
    try {
      await api.request(path, 'PATCH', {
        [field]: cap === '' ? null : Number(cap),
        ...(workspace && { token_budget: tokens === '' ? null : Number(tokens) }),
      }, { 'If-Match': etag });
      onSaved();
      onClose();
    } catch (error) { setError(errorText(error)); }
    finally { setSaving(false); }
  }

  return <dialog ref={dialog} className="workspace-dialog" aria-labelledby="budget-editor-title"
    onCancel={(event) => { event.preventDefault(); if (!saving) onClose(); }}>
    <form onSubmit={save}>
      <header className="workspace-dialog-header">
        <h2 id="budget-editor-title">{target.name} budget</h2>
        <button type="button" className="icon-button" aria-label="Close budget" disabled={saving} onClick={onClose}><X size={16} /></button>
      </header>
      <div className="workspace-dialog-fields">
        <label>Monthly cap (USD)<input type="number" min="0" step="0.000001" value={cap} placeholder="No limit"
          disabled={!etag || saving} onChange={(event) => setCap(event.target.value)} /></label>
        {workspace && <label>Monthly token cap for unpriced runs<input type="number" min="0" step="1" value={tokens}
          placeholder="No limit" disabled={!etag || saving} onChange={(event) => setTokens(event.target.value)} /></label>}
        {month && <p className="home-muted">This month · {usd(month.cost)} spent{workspace && ` · ${(month.unpriced_tokens ?? 0).toLocaleString()} unpriced tokens`}</p>}
        <p className="home-muted">At 100%, new turns pause until the cap is raised or the month resets.</p>
        {error && <p className="form-error" role="alert">{error}</p>}
      </div>
      <footer className="workspace-dialog-footer">
        <button type="button" className="secondary-button" onClick={onClose} disabled={saving}>Cancel</button>
        <button type="submit" className="primary-button" disabled={!etag || saving}>Save budget</button>
      </footer>
    </form>
  </dialog>;
}
