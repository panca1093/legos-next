import { useEffect, useState } from 'react';
import { ChevronDown, Coins, Laptop, Lock, Moon, Network, Server, ShieldCheck, Smartphone, SquareTerminal, Sun, Zap } from 'lucide-react';
import { BTN, FOCUS } from './OnboardingV3';
import { Reveal, SelectMenu, SettingsGroup, SettingsRow, Switch, type SelectOption } from './SettingsControls';
import { UpdateRow } from './UpdateCard';
import type { SettingsViewProps } from './SettingsView';

const notice = 'mb-3 space-y-2 rounded-ds-sm bg-[var(--surface-subtle)] p-3 text-body-sm';
type Access = 'plan' | 'accept-edits' | 'full-access';
const access: readonly SelectOption<Access>[] = [
  { id: 'plan', label: 'Plan', note: 'Reads and plans, edits nothing' },
  { id: 'accept-edits', label: 'Accept edits', note: 'Edits files, asks before commands' },
  { id: 'full-access', label: 'Full access', note: 'Runs everything without asking' },
];
const accessOption = (id: Access) => access.find((option) => option.id === id)!;

type Limits = { usd: number | null; tokens: number | null; version: number };
const used = { usd: 5.62, tokens: 10_785_705 };
const limitFields = [
  { key: 'usd', label: 'Spending', aria: 'Monthly USD limit', icon: Coins, unit: '$', detail: `$${used.usd.toFixed(2)} used` },
  { key: 'tokens', label: 'Tokens without a price', aria: 'Unpriced token limit', icon: Zap, unit: '',
    detail: `${new Intl.NumberFormat('en', { notation: 'compact', maximumFractionDigits: 1 }).format(used.tokens)} used, on engines that report no cost` },
] as const;
const initialLimits: Limits = { usd: null, tokens: null, version: 1 };
const toDraft = ({ usd, tokens }: Limits) => ({ usd: usd?.toString() ?? '', tokens: tokens?.toString() ?? '' });
const parseLimit = (value: string) => value.trim() === '' ? null : Number(value);
const describeLimits = ({ usd, tokens }: Omit<Limits, 'version'>) => `${usd === null ? 'No spending limit' : `$${usd}`} · ${tokens === null ? 'No token limit' : `${tokens} tokens`}`;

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
  const changedKeys = limitFields.map(({ key }) => key).filter((key) => parsed[key] !== baseline[key]);
  const dirty = changedKeys.length > 0;
  const invalid = limitFields.some(({ key }) => {
    const value = parsed[key];
    return value !== null && (!Number.isFinite(value) || value < 0 || (key === 'tokens' && !Number.isSafeInteger(value)));
  });
  const reached = !invalid && changedKeys.some((key) => parsed[key] !== null && used[key] >= parsed[key]!);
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
      setDraft(toDraft(next));
      setResult('saved');
    }, 400);
  };
  return (
    <SettingsGroup title="Monthly limits" note={result === 'saved' ? <span role="status">Limits saved</span> : 'Resets 1 January'}>
      {!current ? <p role="status" className="p-4 text-body-sm text-[var(--ink-muted)]">Loading limits…</p> : (
        <form noValidate onSubmit={(event) => { event.preventDefault(); save(); }}>
          <div className="divide-y divide-[var(--border-subtle)]">
            {limitFields.map(({ key, label, aria, icon, unit, detail }) => (
              <SettingsRow key={key} icon={icon} label={label} detail={detail}>
                <span className="flex h-control-md w-36 items-center gap-1 rounded-ds-sm border border-[var(--border-subtle)] bg-[var(--surface)] px-3 text-body-sm transition-shadow focus-within:border-[var(--accent)] focus-within:ring-4 focus-within:ring-[var(--accent-tint)]">
                  {unit && draft[key] && <span className="text-[var(--ink-muted)]" aria-hidden>{unit}</span>}
                  <input aria-label={aria} inputMode={key === 'usd' ? 'decimal' : 'numeric'} placeholder="No limit" value={draft[key]} disabled={result === 'saving'}
                    className="min-w-0 flex-1 bg-transparent text-[var(--ink)] outline-none placeholder:text-[var(--ink-muted)]"
                    onChange={(event) => {
                      setDraft({ ...draft, [key]: event.target.value });
                      if (result !== 'stale') setResult(undefined);
                    }} />
                </span>
              </SettingsRow>
            ))}
          </div>
          <Reveal open={dirty || result === 'saving' || result === 'stale'}>
            <div className="space-y-3 border-t border-[var(--border-subtle)] px-1 py-3 text-body-sm">
              {invalid && <p role="alert" className="text-[var(--danger)]">Use a number of zero or more. Tokens must be whole.</p>}
              {reached && <p role="status" className="text-[var(--warn)]">Already reached. Saving pauses new work until the limit resets.</p>}
              {result === 'stale' && <>
                <p role="alert">Someone changed the limits while you were editing.</p>
                <p className="text-[var(--ink-muted)]">Now: {describeLimits(current)}<br />Yours: {describeLimits(parsed)}</p>
              </>}
              <div className="flex flex-wrap justify-end gap-2">
                <button type="button" className={BTN.quietSm} aria-label="Cancel limit edits" disabled={result === 'saving'}
                  onClick={() => { setDraft(toDraft(current)); setBaseline(current); setResult(undefined); }}>Cancel</button>
                {result === 'stale' ? <button key="keep" type="button" className={BTN.accentSm} onClick={() => {
                  const edits = Object.fromEntries(changedKeys.map((key) => [key, draft[key]]));
                  setDraft({ ...toDraft(current), ...edits });
                  setBaseline(current);
                  setResult(undefined);
                }}>Keep my edits</button>
                  : <button key="save" className={BTN.accentSm} disabled={!dirty || invalid || result === 'saving'}>{result === 'saving' ? 'Saving…' : 'Save limits'}</button>}
              </div>
            </div>
          </Reveal>
        </form>
      )}
    </SettingsGroup>
  );
}

type Device = { id: string; name: string; paired: string; phone?: boolean; allowed: boolean };
const whenOn = 'allowed once the terminal is on';
const initialDevices: Device[] = [
  { id: 'd1', name: 'Legos Studio on Mac', paired: '22 Dec, 09:14', allowed: false },
  { id: 'd2', name: 'Legos Studio on Mac', paired: '18 Dec, 21:40', allowed: false },
  { id: 'd3', name: 'Legos Studio on iPhone', paired: '12 Dec, 08:02', phone: true, allowed: true },
];

function Devices() {
  const [node, setNode] = useState(true);
  const [here, setHere] = useState(true);
  const [devices, setDevices] = useState(initialDevices);
  const [showOthers, setShowOthers] = useState(false);
  const [removing, setRemoving] = useState<string>();
  const [pairing, setPairing] = useState(true);
  return (
    <SettingsGroup title="Devices and terminal">
      <SettingsRow icon={SquareTerminal} label="Terminal on this server" detail={node ? 'Devices you allow below can open a terminal' : 'Off for every device'}>
        <Switch label="Terminal on this server" checked={node} onChange={setNode} />
      </SettingsRow>
      <SettingsRow icon={Laptop} label="This device" detail={`Legos Studio on Mac · ${here ? node ? 'can open terminals' : whenOn : 'no terminal'}`}>
        <Switch label="Terminal for this device" checked={here} onChange={setHere} />
      </SettingsRow>
      {pairing && (
        <SettingsRow icon={Smartphone} label="Tablet wants to connect" detail="Check that you started this">
          <button type="button" className={BTN.quietSm} onClick={() => setPairing(false)}>Deny</button>
          <button type="button" className={BTN.accentSm} onClick={() => { setPairing(false); setDevices([{ id: 'd4', name: 'Tablet', paired: 'just now', phone: true, allowed: false }, ...devices]); setShowOthers(true); }}>Approve</button>
        </SettingsRow>
      )}
      {devices.length > 0 && (
        <div>
          <button type="button" aria-expanded={showOthers} onClick={() => setShowOthers(!showOthers)}
            className={`flex w-full items-center gap-3 px-1 py-3 text-left text-body font-medium hover:bg-[var(--surface-hover)] ${FOCUS}`}>
            <span className="grid h-8 w-8 shrink-0 place-items-center text-[var(--ink-muted)]"><ChevronDown size={16} aria-hidden className={`transition-transform duration-200 ${showOthers ? '' : '-rotate-90'}`} /></span>
            {devices.length} other {devices.length === 1 ? 'device' : 'devices'}
          </button>
          <Reveal open={showOthers}>
            <ul className="divide-y divide-[var(--border-subtle)] border-t border-[var(--border-subtle)]">
              {devices.map((device) => (
                <li key={device.id}>
                  <SettingsRow icon={device.phone ? Smartphone : Laptop} label={device.name} detail={`Paired ${device.paired}${device.allowed && !node ? ` · ${whenOn}` : ''}`}>
                    <button type="button" className={BTN.quietSm} onClick={() => setRemoving(device.id)}>Remove<span className="sr-only"> {device.name}, paired {device.paired}</span></button>
                    <Switch label={`Terminal for ${device.name}, paired ${device.paired}`} checked={device.allowed}
                      onChange={(allowed) => setDevices(devices.map((entry) => entry.id === device.id ? { ...entry, allowed } : entry))} />
                  </SettingsRow>
                  <Reveal open={removing === device.id}>
                    <div className={notice}>
                      <p>Remove this device? It is signed out and its terminals close.</p>
                      <div className="flex justify-end gap-2">
                        <button type="button" className={BTN.quietSm} onClick={() => setRemoving(undefined)}>Keep</button>
                        <button type="button" className={`${BTN.quietSm} text-[var(--danger)]!`} onClick={() => { setDevices(devices.filter(({ id }) => id !== device.id)); setRemoving(undefined); }}>Remove device</button>
                      </div>
                    </div>
                  </Reveal>
                </li>
              ))}
            </ul>
          </Reveal>
        </div>
      )}
      {!here && <p className="flex items-center gap-2 px-1 py-3 text-body-sm text-[var(--ink-muted)]"><Lock size={14} aria-hidden /> Only a device with terminal access can change these settings.</p>}
    </SettingsGroup>
  );
}

export function GeneralSettings({ settings, update, dark, onToggleDark, onOrganization }: SettingsViewProps) {
  const [policy, setPolicy] = useState<Access>('accept-edits');
  const [pending, setPending] = useState<Access>();
  const rank = (id: Access) => access.findIndex((option) => option.id === id);
  return (
    <div className="space-y-6 text-[var(--ink)]">
      <h2 className="text-display font-semibold">General</h2>
      <SettingsGroup title="New chats"><div>
        <SettingsRow icon={ShieldCheck} label="Chat access" detail={`${accessOption(policy).note}. You can change it in each chat.`}>
          <SelectMenu label="Chat access" value={pending ?? policy} options={access} onChange={(next) => {
            if (rank(next) > rank(policy)) setPending(next);
            else { setPolicy(next); setPending(undefined); }
          }} />
        </SettingsRow>
        <Reveal open={pending !== undefined}>
          <div className={notice}>
            <p><strong className="font-medium">{pending && accessOption(pending).label}</strong> gives agents more freedom in every new chat. {pending && accessOption(pending).note}.</p>
            <div className="flex justify-end gap-2">
              <button type="button" className={BTN.quietSm} onClick={() => setPending(undefined)}>Cancel</button>
              <button type="button" className={BTN.accentSm} onClick={() => { if (pending) setPolicy(pending); setPending(undefined); }}>Use for new chats</button>
            </div>
          </div>
        </Reveal>
      </div></SettingsGroup>
      <MonthlyLimits />
      <Devices />
      <SettingsGroup title="Studio">
        <SettingsRow icon={dark ? Moon : Sun} label="Appearance">
          <div role="group" aria-label="Appearance" className="inline-flex gap-1 rounded-ds-pill border border-[var(--border-subtle)] bg-[var(--surface-subtle)] p-1">
            {([['Light', false], ['Dark', true]] as const).map(([label, value]) => (
              <button key={label} type="button" aria-pressed={dark === value} onClick={() => { if (dark !== value) onToggleDark(); }}
                className={`rounded-ds-pill px-3 py-1 text-label font-medium transition-colors ${FOCUS} ${dark === value ? 'bg-[var(--surface)] text-[var(--ink)] shadow-[var(--shadow-frame)]' : 'text-[var(--ink-muted)] hover:text-[var(--ink)]'}`}>{label}</button>
            ))}
          </div>
        </SettingsRow>
        {onOrganization && <SettingsRow icon={Network} label="Organization" detail="Who reports to whom, and agent handoffs">
          <button type="button" className={BTN.quietSm} onClick={onOrganization}>Open<span className="sr-only"> organization</span></button>
        </SettingsRow>}
        <SettingsRow icon={Server} label="Server" detail={settings.daemonHost}>
          <span className="flex items-center gap-2 text-body-sm text-[var(--ink-secondary)]"><span className="h-2 w-2 rounded-full bg-[var(--ok)]" aria-hidden />Connected</span>
        </SettingsRow>
        <UpdateRow u={update} />
      </SettingsGroup>
    </div>
  );
}
