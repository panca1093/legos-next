import { useEffect, useId, useState, type FormEvent } from 'react';
import { Coins, Zap } from 'lucide-react';
import { Button, Field } from 'virtual:legos-design-system';
import { limitChanges, limitDraft, type LimitDraft } from '../../lib/budgetLimits';
import { ApiError, errorText, type Client, type Schema, type Snapshot } from '../../lib/client';
import { usd } from './BudgetEditor';
import { Reveal, SettingsGroup, SettingsRow } from '../ui/SettingsControls';

type Settings = Schema['WorkspaceSettings'];
type VersionedSettings = Snapshot<Settings> & { etag: string };

const path = '/workspace/settings';
function versioned(snapshot: Snapshot<Settings>): VersionedSettings {
  if (!snapshot.etag) throw new Error('The daemon did not provide a settings version.');
  return { ...snapshot, etag: snapshot.etag };
}

const describe = (draft: LimitDraft) => `${draft.usd.trim() ? `$${draft.usd.trim()}` : 'No spending limit'} · ${draft.tokens.trim() ? `${draft.tokens.trim()} tokens` : 'No token limit'}`;
const compact = new Intl.NumberFormat('en', { notation: 'compact', maximumFractionDigits: 1 });
const fields = [
  { key: 'usd', label: 'Spending', aria: 'Monthly USD limit', icon: Coins, unit: '$', inputMode: 'decimal' },
  { key: 'tokens', label: 'Tokens without a price', aria: 'Unpriced token limit', icon: Zap, unit: '', inputMode: 'numeric' },
] as const;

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

  const detail = {
    usd: month?.cost == null ? 'Spend unknown' : `${usd(month.cost)} used`,
    tokens: `${month?.unpriced_tokens == null ? 'Usage unknown' : `${compact.format(month.unpriced_tokens)} used`}, on engines that report no cost`,
  };
  const resets = month?.resets_at
    ? `Resets ${new Date(month.resets_at).toLocaleDateString('en-GB', { day: 'numeric', month: 'long' })}`
    : 'Reset date unknown';

  return (
    <SettingsGroup title="Monthly limits" note={saved ? <span role="status">Limits saved</span> : baseline && resets}>
      {!baseline ? error ? (
        <div className="space-y-2 px-1 py-3 text-body-sm">
          <p role="alert" className="text-[var(--danger)]">{error}</p>
          <Button variant="quiet" size="sm" onClick={() => { setError(''); setAttempt((n) => n + 1); }}>Retry loading limits</Button>
        </div>
      ) : <p role="status" className="px-1 py-3 text-body-sm text-[var(--ink-muted)]">Loading limits…</p> : (
        <form noValidate onSubmit={save}>
          <fieldset className="divide-y divide-[var(--border-subtle)]" disabled={pending || stale}>
            {fields.map(({ key, label, aria, icon, unit, inputMode }) => (
              <SettingsRow key={key} icon={icon} label={label} detail={detail[key]}>
                <Field id={`${id}-${key}`} label={aria} value={draft[key]} placeholder="No limit" inputMode={inputMode}
                  className="w-36 [&_.lx-field-label]:sr-only [&_.lx-input:not(:focus-within)]:border-[var(--border-subtle)]! [&_input]:min-h-0! [&_input]:px-0!"
                  trailing={unit && draft[key] ? <span className="order-first" aria-hidden>{unit}</span> : undefined}
                  onChange={(event: React.ChangeEvent<HTMLInputElement>) => change(key, event.target.value)} />
              </SettingsRow>
            ))}
          </fieldset>
          <Reveal open={dirty || Boolean(invalid) || pending || stale}>
            <div className="space-y-3 border-t border-[var(--border-subtle)] px-1 py-3 text-body-sm">
              {error && <p role="alert" className="text-[var(--danger)]">{error}</p>}
              {invalid && <p role="alert" className="text-[var(--danger)]">Use a number of zero or more. Tokens must be whole.</p>}
              {(reachedUsd || reachedTokens) && <p role="status" className="text-[var(--warn)]">Already reached. Saving pauses new work until the limit resets.</p>}
              {stale && <>
                <p role="alert">Someone changed the limits while you were editing.</p>
                {latest ? <p className="text-[var(--ink-muted)]">Now: {describe(limitDraft(latest.data))}<br />Yours: {describe(draft)}</p>
                  : pending && <p role="status">Loading current limits…</p>}
              </>}
              <div className="flex flex-wrap justify-end gap-2">
                <Button variant="quiet" size="sm" disabled={pending} onClick={cancel}>Cancel<span className="sr-only"> limit edits</span></Button>
                {/* Keys stop React reusing Keep's node as Save mid-click, which would submit the form. */}
                {!stale ? (
                  <Button key="save" type="submit" variant="accent" size="sm" disabled={!dirty || Boolean(invalid) || pending}>
                    {pending ? 'Saving…' : 'Save limits'}
                  </Button>
                ) : latest ? (
                  <Button key="keep" variant="accent" size="sm" onClick={() => apply(latest, {
                    ...(usdLimit !== undefined && { usd: draft.usd }),
                    ...(tokenLimit !== undefined && { tokens: draft.tokens }),
                  })}>Keep my edits</Button>
                ) : !pending && <Button variant="quiet" size="sm" onClick={() => void compare()}>Retry loading current limits</Button>}
              </div>
            </div>
          </Reveal>
        </form>
      )}
    </SettingsGroup>
  );
}
