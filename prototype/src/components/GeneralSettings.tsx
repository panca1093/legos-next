import { useEffect, useId, useState, type ReactNode } from 'react';
import { BTN, FIELD, FOCUS } from './OnboardingV3';
import { UpdateRow } from './UpdateCard';
import type { SettingsViewProps } from './SettingsView';

const muted = 'text-body-sm text-[var(--ink-muted)]';
const section = 'space-y-3 border-t border-[var(--border-subtle)] pt-4';
const title = 'text-heading font-semibold';
const warning = 'space-y-2 rounded-ds-sm border border-[var(--border-strong)] bg-[var(--surface-subtle)] p-3 text-body-sm';
const access = [
  ['Plan', 'Review and plan without making edits.'],
  ['Accept edits', 'Allow edits and ask before running commands.'],
  ['Full access', 'Allow edits and commands without asking.'],
] as const;

function Row({ label, detail, children }: { label: ReactNode; detail: ReactNode; children?: ReactNode }) {
  return (
    <div className="flex flex-wrap items-center justify-between gap-2 py-2">
      <div className="min-w-0 flex-1 basis-40">
        <div className="text-body font-medium">{label}</div>
        <div className={muted}>{detail}</div>
      </div>
      {children}
    </div>
  );
}

type Limits = { usd: number | null; tokens: number | null; version: number };
const limitFields = [['usd', 'Monthly USD limit'], ['tokens', 'Unpriced token limit']] as const;
const initialLimits: Limits = { usd: null, tokens: null, version: 1 };
const toDraft = ({ usd, tokens }: Limits) => ({ usd: usd?.toString() ?? '', tokens: tokens?.toString() ?? '' });
const parseLimit = (value: string) => value === '' ? null : Number(value);
const describeLimits = ({ usd, tokens }: Omit<Limits, 'version'>) => `USD ${usd ?? 'No limit'} · Unpriced tokens ${tokens ?? 'No limit'}`;

function MonthlyLimits() {
  const [current, setCurrent] = useState<Limits>();
  const [baseline, setBaseline] = useState(initialLimits);
  const [draft, setDraft] = useState(toDraft(initialLimits));
  const [result, setResult] = useState<'saving' | 'saved' | 'stale'>();
  useEffect(() => {
    const load = window.setTimeout(() => setCurrent(initialLimits), 160);
    return () => window.clearTimeout(load);
  }, []);
  const parsed = { usd: parseLimit(draft.usd), tokens: parseLimit(draft.tokens) };
  const changedKeys = limitFields.map(([key]) => key).filter((key) => parsed[key] !== baseline[key]);
  const dirty = changedKeys.length > 0;
  const invalid = limitFields.some(([key]) => {
    const value = parsed[key];
    return value !== null && (!Number.isFinite(value) || value < 0 || (key === 'tokens' && !Number.isSafeInteger(value)));
  });
  const save = () => {
    if (!current || !dirty || invalid || result === 'saving') return;
    if (current.version !== baseline.version) {
      setResult('stale');
      return;
    }
    const changes = Object.fromEntries(changedKeys.map((key) => [key, parsed[key]]));
    setResult('saving');
    window.setTimeout(() => {
      const next = { ...current, ...changes, version: current.version + 1 };
      setCurrent(next);
      setBaseline(next);
      setResult('saved');
    }, 180);
  };
  return (
    <section className={section}>
      <h3 className={title}>Monthly limits</h3>
      {!current ? <p role="status" className={muted}>Loading limits…</p> : (
        <form noValidate className="space-y-3" onSubmit={(event) => { event.preventDefault(); save(); }}>
          <p className={muted}>Usage and reset time are unavailable.</p>
          <p className={muted}>Leave a field blank for no limit. Zero blocks new work in that category.</p>
          <div className="grid gap-3 sm:grid-cols-2">
            {limitFields.map(([key, label]) => (
              <label key={key} className="space-y-1 text-body-sm">
                <span className="block">{label}</span>
                <input aria-label={label} type="number" min={0} step={key === 'usd' ? 'any' : 1} placeholder="No limit" className={FIELD}
                  value={draft[key]} disabled={result === 'saving'} onChange={(event) => {
                    setDraft({ ...draft, [key]: event.target.value });
                    if (result !== 'stale') setResult(undefined);
                  }} />
              </label>
            ))}
          </div>
          {invalid && <p role="alert" className={warning}>Enter non-negative limits and whole unpriced tokens.</p>}
          {!invalid && (parsed.usd === 0 || parsed.tokens === 0) && <p className={warning}>A zero limit is already reached.</p>}
          {result === 'stale' && (
            <div className={warning}>
              <p role="alert">Limits changed while you were editing. Review the current values before saving.</p>
              <p>Current · {describeLimits(current)}</p>
              <p>Your draft · {describeLimits(parsed)}</p>
              <button type="button" className={BTN.quiet} onClick={() => {
                const edits = Object.fromEntries(changedKeys.map((key) => [key, draft[key]]));
                setDraft({ ...toDraft(current), ...edits });
                setBaseline(current);
                setResult(undefined);
              }}>
                Keep my edits
              </button>
            </div>
          )}
          <div className="flex flex-wrap items-center gap-2">
            <button className={BTN.accent} disabled={!dirty || invalid || result === 'saving' || result === 'stale'}>{result === 'saving' ? 'Saving…' : 'Save limits'}</button>
            <button type="button" className={BTN.quiet} aria-label="Cancel limit edits" disabled={result === 'saving'} onClick={() => { setDraft(toDraft(current)); setBaseline(current); setResult(undefined); }}>Cancel</button>
            {result === 'saved' && <span role="status" className={muted}>Limits saved.</span>}
          </div>
          <details className={muted}>
            <summary className={FOCUS}>Preview a concurrent change</summary>
            <button type="button" className={BTN.quiet} disabled={result === 'saving' || result === 'stale'} onClick={() => {
              const next = { ...current, usd: current.usd === 25 ? 50 : 25, version: current.version + 1 };
              setCurrent(next);
              if (!dirty) { setBaseline(next); setDraft(toDraft(next)); }
            }}>Change saved USD limit</button>
          </details>
        </form>
      )}
    </section>
  );
}

function Devices() {
  const [node, setNode] = useState(false);
  const [devices, setDevices] = useState([{ name: 'This Mac', current: true, allowed: true }, { name: 'Work laptop', current: false, allowed: false }]);
  const [revoking, setRevoking] = useState('');
  const [pairing, setPairing] = useState(true);
  const canManage = devices.some((device) => device.current && device.allowed);
  return (
    <section className={section}>
      <h3 className={title}>Devices and terminal</h3>
      <p className={muted}>The node and the paired device must both allow terminal access. Turning either gate off closes affected terminals.</p>
      <div className="divide-y divide-[var(--border-subtle)]">
        <Row label="Terminal on this node" detail={node ? 'Enabled · Local daemon' : 'Disabled · Local daemon'}>
          <button type="button" className={BTN.quiet} disabled={!node && !canManage} onClick={() => setNode(!node)}>
            {node ? 'Turn off node terminal' : 'Turn on node terminal'}
          </button>
        </Row>
        {devices.map((device) => (
          <Row key={device.name} label={device.current ? `${device.name} (this device)` : device.name} detail={
            !device.allowed ? 'Terminal permission off' : node ? 'Terminal access enabled' : 'Permission granted, node disabled'
          }>
            <div className="flex flex-wrap gap-2">
              <button type="button" className={BTN.quiet} aria-label={`${device.allowed ? 'Deny' : 'Allow'} terminal for ${device.name}`} disabled={!canManage}
                onClick={() => setDevices(devices.map((entry) => entry === device ? { ...entry, allowed: !entry.allowed } : entry))}>
                {device.allowed ? 'Deny terminal' : 'Allow terminal'}
              </button>
              {!device.current && <button type="button" className={BTN.quiet} disabled={!canManage} onClick={() => setRevoking(device.name)}>Revoke</button>}
            </div>
          </Row>
        ))}
        {pairing && canManage && (
          <Row label="Pairing request · Tablet" detail="Review the device before allowing it to connect.">
            <div className="flex flex-wrap gap-2">
              <button type="button" className={BTN.quiet} onClick={() => setPairing(false)}>Deny pairing</button>
              <button type="button" className={BTN.quiet} onClick={() => { setDevices([...devices, { name: 'Tablet', current: false, allowed: false }]); setPairing(false); }}>Approve pairing</button>
            </div>
          </Row>
        )}
      </div>
      {revoking && (
        <div className={warning}>
          <p>Revoke {revoking}? This disconnects the device and closes its terminals.</p>
          <button type="button" className={BTN.quiet} onClick={() => setRevoking('')}>Cancel revocation</button>
          <button type="button" className={BTN.quiet} disabled={!canManage} onClick={() => { setDevices(devices.filter((device) => device.name !== revoking)); setRevoking(''); }}>Confirm revocation</button>
        </div>
      )}
      {!canManage && <p className={muted}>This device lacks permission to grant terminal access or approve pairing.</p>}
      <p className={muted}>For a remote node, enable terminals on the host with <code className="break-words font-mono">studio config set terminal.enabled true</code>.</p>
    </section>
  );
}

export function GeneralSettings({ settings, update, dark, onToggleDark, onOrganization }: SettingsViewProps) {
  const policyId = useId();
  const [policy, setPolicy] = useState<number>(0);
  const [pending, setPending] = useState<number>();
  return (
    <div className="space-y-6 text-[var(--ink)]">
      <header>
        <h2 className="text-display font-semibold">General</h2>
        <p className={muted}>Set workspace defaults and manage this node.</p>
      </header>
      <section className={section}>
        <h3 className={title}>Workspace defaults</h3>
        <p className={muted}>Chats can override the default. A goal inherits the policy of its starting chat.</p>
        <Row label={<label htmlFor={policyId}>Chat access</label>} detail={access[policy][1]}>
          <select id={policyId} className={`${FIELD} max-w-full sm:max-w-[200px]`} value={pending ?? policy} onChange={(event) => {
            const next = Number(event.target.value);
            if (next > policy) setPending(next);
            else { setPolicy(next); setPending(undefined); }
          }}>
            {access.map(([label], index) => <option key={label} value={index}>{label}</option>)}
          </select>
        </Row>
        {pending !== undefined && (
          <div className={warning}>
            <p>{access[pending][1]} Apply this broader default to new chats?</p>
            <button type="button" className={BTN.quiet} onClick={() => setPending(undefined)}>Cancel access change</button>
            <button type="button" className={BTN.accent} onClick={() => { setPolicy(pending); setPending(undefined); }}>Confirm access change</button>
          </div>
        )}
        <div className="divide-y divide-[var(--border-subtle)]">
          <Row label="Auto-save space memory" detail="Unavailable · Runtime support is unverified." />
          <Row label="Clean up worktrees after PR" detail="Unavailable · Runtime support is unverified." />
        </div>
      </section>
      <MonthlyLimits />
      <Devices />
      <section className={section}>
        <h3 className={title}>This device</h3>
        <Row label="Studio theme" detail={dark ? 'Dark' : 'Light'}>
          <button type="button" className={BTN.quiet} onClick={onToggleDark}>Switch to {dark ? 'light' : 'dark'}</button>
        </Row>
      </section>
      {onOrganization && <section className={section}>
        <h3 className={title}>Organization</h3>
        <Row label="Org chart and A2A" detail="Reporting lines, delegation and agent handoffs.">
          <button type="button" className={BTN.quiet} onClick={onOrganization}>View organization</button>
        </Row>
      </section>}
      <section className={section}>
        <h3 className={title}>System</h3>
        <Row label="Daemon address" detail={<span className="break-all">{settings.daemonHost} · Connection status unavailable</span>} />
        <UpdateRow u={update} />
      </section>
    </div>
  );
}
