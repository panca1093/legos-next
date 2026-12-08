import { useEffect, useRef, useState, type FormEvent } from 'react';
import { Button, Field, IconButton } from 'virtual:legos-design-system';
import { errorText, type Client, type Schema } from '../lib/client';

export type BudgetTarget = { scope: 'workspace' | 'space' | 'agent'; scope_id: string; name: string };
export const workspaceBudget: BudgetTarget = { scope: 'workspace', scope_id: 'workspace', name: 'Workspace' };

export function usd(value: number | string | null | undefined) {
  return value == null ? '—' : new Intl.NumberFormat('en-US', { style: 'currency', currency: 'USD',
    maximumFractionDigits: Number(value) !== 0 && Math.abs(Number(value)) < 0.01 ? 6 : 2 }).format(Number(value));
}

export function readUsdLimit(input: string) {
  const value = input.trim();
  if (!value) return null;
  const amount = Number(value);
  if (!/^\d*\.?\d+$/.test(value) || !Number.isFinite(amount)) {
    throw new Error('Enter a non-negative USD amount or leave the field blank.');
  }
  return amount;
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
    if (!etag || saving) return;
    const tokenLimit = tokens.trim() === '' ? null : Number(tokens);
    if (workspace && tokenLimit !== null && (!/^\d+$/.test(tokens.trim()) || !Number.isSafeInteger(tokenLimit))) {
      setError('Enter a whole number of tokens or leave the field blank.');
      return;
    }
    setSaving(true);
    setError('');
    try {
      await api.request(path, 'PATCH', {
        [field]: readUsdLimit(cap),
        ...(workspace && { token_budget: tokenLimit }),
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
        <IconButton icon="x" label="Close budget" onClick={() => { if (!saving) onClose(); }} />
      </header>
      <fieldset className="workspace-dialog-fields home-budget-fields" disabled={!etag || saving}>
        <Field id="monthly-cap-usd" label="Monthly cap (USD)" inputMode="decimal" value={cap} placeholder="No limit"
          onChange={(event: React.ChangeEvent<HTMLInputElement>) => setCap(event.target.value)} />
        {workspace && <Field id="monthly-cap-tokens" label="Monthly token cap for unpriced runs" inputMode="numeric"
          value={tokens} placeholder="No limit" onChange={(event: React.ChangeEvent<HTMLInputElement>) => setTokens(event.target.value)} />}
        {month && <p className="home-muted">This month · {usd(month.cost)} spent{workspace && ` · ${(month.unpriced_tokens ?? 0).toLocaleString()} unpriced tokens`}</p>}
        <p className="home-muted">At 100%, new turns pause until the cap is raised or the month resets.</p>
        {error && <p className="form-error" role="alert">{error}</p>}
      </fieldset>
      <footer className="workspace-dialog-footer">
        <Button variant="quiet" onClick={onClose} disabled={saving}>Cancel</Button>
        <Button type="submit" variant="primary" disabled={!etag || saving}>Save budget</Button>
      </footer>
    </form>
  </dialog>;
}
