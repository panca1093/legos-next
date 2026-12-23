import { useEffect, useId, useState, type FormEvent } from 'react';
import { Button, Field } from 'virtual:legos-design-system';
import { limitChanges, limitDraft, type LimitDraft } from '../lib/budgetLimits';
import { ApiError, errorText, type Client, type Schema, type Snapshot } from '../lib/client';
import { usd } from './BudgetEditor';

type Settings = Schema['WorkspaceSettings'];
type VersionedSettings = Snapshot<Settings> & { etag: string };

const path = '/workspace/settings';
const muted = 'text-body-sm text-[var(--ink-muted)]';
const warning = 'space-y-2 rounded-ds-sm border border-[var(--border-strong)] bg-[var(--surface-subtle)] p-3 text-body-sm';

function versioned(snapshot: Snapshot<Settings>): VersionedSettings {
  if (!snapshot.etag) throw new Error('The daemon did not provide a settings version.');
  return { ...snapshot, etag: snapshot.etag };
}

const describe = (draft: LimitDraft) => `USD ${draft.usd.trim() || 'No limit'} · Unpriced tokens ${draft.tokens.trim() || 'No limit'}`;

export function MonthlyLimits({ api, onSaved }: { api: Client; onSaved?: () => void }) {
  const id = useId();
  const [baseline, setBaseline] = useState<VersionedSettings>();
  const [draft, setDraft] = useState<LimitDraft>({ usd: '', tokens: '' });
  const [attempt, setAttempt] = useState(0);
  const [error, setError] = useState('');
  const [pending, setPending] = useState(false);
  const [saved, setSaved] = useState(false);
  const [stale, setStale] = useState(false);
  const [latest, setLatest] = useState<VersionedSettings>();

  useEffect(() => {
    let active = true;
    api.request<Settings>(path).then(versioned).then((snapshot) => {
      if (!active) return;
      setBaseline(snapshot);
      setDraft(limitDraft(snapshot.data));
    }).catch((error) => { if (active) setError(errorText(error)); });
    return () => { active = false; };
  }, [api, attempt]);

  let changes: ReturnType<typeof limitChanges> = {};
  let invalid = '';
  if (baseline) {
    try { changes = limitChanges(draft, baseline.data); }
    catch (error) { invalid = errorText(error); }
  }
  const month = (latest ?? baseline)?.data.spend?.month;
  const usdLimit = changes.monthly_spend_limit_usd;
  const tokenLimit = changes.token_budget;
  const reachedUsd = usdLimit != null && (usdLimit === 0 || (month?.cost != null && month.cost >= Number(usdLimit)));
  const reachedTokens = tokenLimit != null && (tokenLimit === 0 || (month?.unpriced_tokens != null && month.unpriced_tokens >= tokenLimit));
  const dirty = Object.keys(changes).length > 0;

  function apply(snapshot: VersionedSettings, edits: Partial<LimitDraft> = {}) {
    setBaseline(snapshot);
    setDraft({ ...limitDraft(snapshot.data), ...edits });
    setStale(false);
    setLatest(undefined);
    setError('');
  }

  async function compare() {
    setPending(true);
    setError('');
    try { setLatest(versioned(await api.request<Settings>(path))); }
    catch (error) { setError(errorText(error)); }
    finally { setPending(false); }
  }

  async function save(event: FormEvent) {
    event.preventDefault();
    if (!baseline || !dirty || invalid || pending || stale) return;
    setPending(true);
    setError('');
    setSaved(false);
    try {
      const snapshot = versioned(await api.request<Settings>(path, 'PATCH', changes, { 'If-Match': baseline.etag }));
      apply(snapshot);
      setSaved(true);
      onSaved?.();
    } catch (error) {
      if (error instanceof ApiError && error.status === 412) {
        setStale(true);
        await compare();
      } else {
        setError(errorText(error));
      }
    } finally {
      setPending(false);
    }
  }

  function cancel() {
    if (!baseline) return;
    apply(latest ?? baseline);
    setSaved(false);
    if (stale && !latest) {
      setBaseline(undefined);
      setAttempt((n) => n + 1);
    } else {
      requestAnimationFrame(() => document.getElementById(`${id}-usd`)?.focus());
    }
  }

  function change(field: keyof LimitDraft, value: string) {
    setDraft((previous) => ({ ...previous, [field]: value }));
    setSaved(false);
    setError('');
  }

  return (
    <section aria-labelledby={id} className="space-y-3 border-t border-[var(--border-subtle)] pt-4">
      <h3 id={id} className="text-heading font-semibold">Monthly limits</h3>
      {error && <p className={warning} role="alert">{error}</p>}
      {!baseline ? error ? (
        <Button variant="quiet" onClick={() => { setError(''); setAttempt((n) => n + 1); }}>Retry loading limits</Button>
      ) : <p role="status" className={muted}>Loading limits…</p> : (
        <form className="space-y-3" onSubmit={save}>
          <p className={muted}>
            This month · USD spent: {month?.cost == null ? 'Unknown' : usd(month.cost)}
            {' · '}Unpriced tokens used: {month?.unpriced_tokens?.toLocaleString() ?? 'Unknown'}
            {' · '}Resets: {month?.resets_at
              ? new Date(month.resets_at).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' })
              : 'Unknown'}
          </p>
          <p className={muted}>Leave a field blank for no limit. Zero blocks new work in that category.</p>
          <fieldset className="grid gap-3 sm:grid-cols-2" disabled={pending || stale}>
            <Field id={`${id}-usd`} label="Monthly USD limit" value={draft.usd} placeholder="No limit" inputMode="decimal"
              onChange={(event: React.ChangeEvent<HTMLInputElement>) => change('usd', event.target.value)} />
            <Field id={`${id}-tokens`} label="Unpriced token limit" value={draft.tokens} placeholder="No limit" inputMode="numeric"
              onChange={(event: React.ChangeEvent<HTMLInputElement>) => change('tokens', event.target.value)} />
          </fieldset>
          {invalid && <p role="alert" className={warning}>{invalid}</p>}
          {(reachedUsd || reachedTokens) && (
            <p role="status" className={warning}>
              {reachedUsd && (usdLimit === 0 ? 'A zero USD limit is already reached. ' : 'This month’s spend has already reached the draft USD limit. ')}
              {reachedTokens && (tokenLimit === 0 ? 'A zero token limit is already reached. ' : 'This month’s usage has already reached the draft token limit. ')}
              Saving pauses new work in {reachedUsd && reachedTokens ? 'both categories' : 'that category'}.
            </p>
          )}
          {stale && (
            <div className={warning}>
              <p role="alert">Limits changed while you were editing. Review the current values before saving.</p>
              {latest ? <>
                <p>Current · {describe(limitDraft(latest.data))}</p>
                <p>Your draft · {describe(draft)}</p>
                <Button variant="quiet" onClick={() => apply(latest, {
                  ...(usdLimit !== undefined && { usd: draft.usd }),
                  ...(tokenLimit !== undefined && { tokens: draft.tokens }),
                })}>Keep my edits</Button>
              </> : pending ? <p role="status">Loading current limits…</p>
                : <Button variant="quiet" onClick={() => void compare()}>Retry loading current limits</Button>}
            </div>
          )}
          <div className="flex flex-wrap items-center gap-2">
            <Button type="submit" variant="primary" disabled={!dirty || Boolean(invalid) || pending || stale}>
              {pending && !stale ? 'Saving…' : 'Save limits'}
            </Button>
            <Button variant="quiet" disabled={pending} onClick={cancel}>Cancel limit edits</Button>
            {saved && <span role="status" className={muted}>Limits saved.</span>}
          </div>
        </form>
      )}
    </section>
  );
}
