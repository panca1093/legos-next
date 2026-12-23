import { useEffect, useRef, useState, type ReactNode } from 'react';
import { ChevronDown, Laptop, Lock, Moon, Network, Server, ShieldCheck, Smartphone, SquareTerminal, Sun } from 'lucide-react';
import { Button, Segmented, Select, Switch } from 'virtual:legos-design-system';
import { ACCESS_LEVELS, type AccessLevel } from '../lib/accessLevels';
import { errorText, type Client, type Schema } from '../lib/client';
import { UpdateRow, type AppUpdate } from './AppUpdate';
import { PairRequestPrompt, type usePendingPairRequests } from './PairRequestPrompt';
import { Reveal, SettingsGroup, SettingsRow } from './SettingsControls';

type TerminalSettings = {
  enabled: boolean;
  devices: Schema['Device'][];
  remote: boolean;
  canGrant: boolean;
  currentDeviceId: string;
};

type GeneralSettingsProps = {
  api: Client;
  daemonOrigin: string;
  daemonConnection?: 'connecting' | 'connected' | 'offline';
  update: AppUpdate;
  dark: boolean;
  onToggleDark: () => void;
  returnToOrganization?: boolean;
  onOrganization?: () => void;
  policy: AccessLevel;
  onPolicyChange: (policy: AccessLevel) => Promise<boolean>;
  limits: ReactNode;
  terminalSettings?: TerminalSettings;
  onTerminalChanged: () => Promise<number>;
  pairRequests: ReturnType<typeof usePendingPairRequests>;
};

const notice = 'mx-4 mb-3 space-y-2 rounded-ds-sm bg-[var(--surface-subtle)] p-3 text-body-sm';
// The app's 44px touch rule would stretch a switch into a circle; the hit area grows instead.
const switchSize = '[&_.lx-switch]:relative [&_.lx-switch]:min-h-0! [&_.lx-switch]:min-w-0! [&_.lx-switch]:after:absolute [&_.lx-switch]:after:-inset-3';
const connectionLabels = { connecting: 'Connecting', connected: 'Connected', offline: 'Offline' } as const;
const connectionDots = { connecting: 'bg-[var(--warn)]', connected: 'bg-[var(--ok)]', offline: 'bg-[var(--danger)]' } as const;
const accessNotes: Record<AccessLevel, string> = {
  plan: 'Reads and plans, edits nothing',
  'accept-edits': 'Edits files, asks before commands',
  'full-access': 'Runs everything without asking',
};
const accessOptions = ACCESS_LEVELS.map(({ id, label }) => ({
  id, label, note: id === 'plan' ? `${accessNotes[id]}. Engines without a read-only mode ask before each change.` : accessNotes[id],
}));

// last_seen_at is written once, at pairing.
const paired = (device: Schema['Device']) => device.last_seen_at
  ? `Paired ${new Date(device.last_seen_at).toLocaleString('en-GB', { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' })}`
  : 'Paired date unknown';
const deviceIcon = (device: Schema['Device']) => /ios|iphone|ipad|android/i.test(device.platform ?? '') ? Smartphone : Laptop;

function Devices({ api, terminalSettings, onTerminalChanged, pairRequests }:
  Pick<GeneralSettingsProps, 'api' | 'terminalSettings' | 'onTerminalChanged' | 'pairRequests'>) {
  const [revokingId, setRevokingId] = useState<string>();
  const [showOthers, setShowOthers] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState('');

  async function updateTerminal(enabled: boolean, device?: string) {
    setSaving(true);
    setError('');
    try {
      if (device) await api.request(`/devices/${device}/permissions`, 'PUT', { terminal: enabled });
      else await api.request('/node/settings', 'PATCH', { terminal: { enabled } });
      await onTerminalChanged();
    } catch (reason) {
      setError(errorText(reason));
    } finally {
      setSaving(false);
    }
  }

  async function revokeDevice(id: string) {
    setSaving(true);
    setError('');
    try {
      await api.request(`/devices/${id}`, 'DELETE');
      setRevokingId(undefined);
      await onTerminalChanged();
    } catch (reason) {
      setError(errorText(reason));
    } finally {
      setSaving(false);
    }
  }

  if (!terminalSettings) {
    return (
      <SettingsGroup title="Devices and terminal">
        <p className="p-4 text-body-sm text-[var(--ink-muted)]">Device and terminal status unavailable.</p>
      </SettingsGroup>
    );
  }
  const { enabled, remote, canGrant, currentDeviceId } = terminalSettings;
  const devices = terminalSettings.devices.filter((device) => device.id && !device.revoked_at);
  const current = devices.find((device) => device.id === currentDeviceId);
  const others = devices.filter((device) => device !== current);
  const terminalLabel = remote ? 'Terminal on this server' : 'Terminal on this Mac';
  const permitted = (device: Schema['Device']) => device.permissions?.includes('terminal') ?? false;

  const removeButton = (device: Schema['Device']) => (
    <Button variant="quiet" size="sm" disabled={saving} onClick={() => setRevokingId(device.id)}>
      Remove<span className="sr-only"> {device.name}, {paired(device).replace('Paired', 'paired')}</span>
    </Button>
  );
  const confirmRemove = (device: Schema['Device']) => (
    <Reveal open={revokingId === device.id}>
      <div className={notice}>
        <p>Remove this device? It is signed out and its terminals close.</p>
        <div className="flex flex-wrap justify-end gap-2">
          <Button variant="quiet" size="sm" disabled={saving} onClick={() => setRevokingId(undefined)}>Keep</Button>
          <Button variant="danger" size="sm" disabled={saving} onClick={() => void revokeDevice(device.id!)}>Remove device</Button>
        </div>
      </div>
    </Reveal>
  );

  return (
    <SettingsGroup title="Devices and terminal">
      {error && <p role="alert" className="px-4 py-3 text-body-sm text-[var(--danger)]">{error}</p>}
      <SettingsRow icon={SquareTerminal} label={terminalLabel} detail={<>
        {enabled ? 'Devices you allow below can open a terminal' : 'Off for every device'}
        {remote && !enabled && <span className="block">Enable terminals on the remote host with <code className="break-words font-mono">studio config set terminal.enabled true</code>.</span>}
      </>}>
        <Switch label={terminalLabel} checked={enabled} disabled={saving || (!enabled && (!canGrant || remote))}
          onChange={(next) => void updateTerminal(next)} />
      </SettingsRow>
      {current && (
        <div>
          <SettingsRow icon={deviceIcon(current)} label="This device"
            detail={`${current.name}${enabled ? permitted(current) ? ' · can open terminals' : ' · no terminal' : ''}`}>
            {removeButton(current)}
            {canGrant && <Switch label="Terminal for this device" checked={enabled && permitted(current)} disabled={saving || !enabled}
              onChange={(next) => void updateTerminal(next, current.id)} />}
          </SettingsRow>
          {confirmRemove(current)}
        </div>
      )}
      {(canGrant || others.length > 0) && (
        <div>
          {canGrant && (
            <div className={pairRequests.items.length ? `p-4 ${others.length ? 'border-b border-[var(--border-subtle)]' : ''}` : 'sr-only has-[[role=alert]]:not-sr-only has-[[role=alert]]:p-4'}>
              <PairRequestPrompt api={api} items={pairRequests.items}
                onResolved={(id) => { pairRequests.remove(id); void onTerminalChanged(); }} onFailed={() => void pairRequests.reload()} />
            </div>
          )}
          {others.length > 0 && <>
            <button type="button" data-ds-raw="full-width fold row" aria-expanded={showOthers} onClick={() => setShowOthers(!showOthers)}
              className="flex w-full items-center gap-3 px-4 py-3 text-left text-body font-medium hover:bg-[var(--surface-hover)] focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[var(--accent)]">
              <span className="grid h-8 w-8 shrink-0 place-items-center text-[var(--ink-muted)]"><ChevronDown size={16} aria-hidden className={`transition-transform duration-200 ${showOthers ? '' : '-rotate-90'}`} /></span>
              {others.length} other {others.length === 1 ? 'device' : 'devices'}
            </button>
            <Reveal open={showOthers}>
              <ul className="divide-y divide-[var(--border-subtle)] border-t border-[var(--border-subtle)]">
                {others.map((device) => (
                  <li key={device.id}>
                    <SettingsRow icon={deviceIcon(device)} label={device.name} detail={paired(device)}>
                      {canGrant && <>
                        {removeButton(device)}
                        <Switch label={`Terminal for ${device.name}, ${paired(device).replace('Paired', 'paired')}`}
                          checked={enabled && permitted(device)} disabled={saving || !enabled}
                          onChange={(next) => void updateTerminal(next, device.id)} />
                      </>}
                    </SettingsRow>
                    {confirmRemove(device)}
                  </li>
                ))}
              </ul>
            </Reveal>
          </>}
        </div>
      )}
      {!canGrant && <p className="flex items-center gap-2 px-4 py-3 text-body-sm text-[var(--ink-muted)]"><Lock size={14} aria-hidden /> Only a device with terminal access can change these settings.</p>}
    </SettingsGroup>
  );
}

export function GeneralSettings({
  api, daemonOrigin, daemonConnection, update, dark, onToggleDark, returnToOrganization, onOrganization,
  policy, onPolicyChange, limits, terminalSettings, onTerminalChanged, pairRequests,
}: GeneralSettingsProps) {
  const organization = useRef<HTMLSpanElement>(null);
  useEffect(() => { if (returnToOrganization) organization.current?.querySelector('button')?.focus(); }, [returnToOrganization]);
  const [pending, setPending] = useState<AccessLevel>();
  const [saving, setSaving] = useState(false);
  const [version, setVersion] = useState<string>();
  useEffect(() => {
    let live = true;
    void api.request<Schema['Node']>('/node')
      .then(({ data }) => { if (live) setVersion(data.version); })
      .catch(() => { if (live) setVersion(undefined); });
    return () => { live = false; };
  }, [api]);

  const rank = (value: AccessLevel) => ACCESS_LEVELS.findIndex(({ id }) => id === value);
  async function applyPolicy(next: AccessLevel) {
    setSaving(true);
    try {
      if (await onPolicyChange(next)) setPending(undefined);
    } finally {
      setSaving(false);
    }
  }
  const pendingLevel = accessOptions.find(({ id }) => id === pending);

  return (
    <div role="region" aria-label="General" className={`space-y-6 text-[var(--ink)] ${switchSize}`}>
      <SettingsGroup title="New chats"><div>
        <SettingsRow icon={ShieldCheck} label="Chat access" detail={`${accessNotes[policy]}. You can change it in each chat.`}>
          <Select label="Chat access" value={pending ?? policy} options={accessOptions} disabled={saving} onChange={(id) => {
            const next = id as AccessLevel;
            if (rank(next) > rank(policy)) {
              setPending(next);
            } else {
              setPending(undefined);
              if (next !== policy) void applyPolicy(next);
            }
          }} />
        </SettingsRow>
        <Reveal open={pending !== undefined}>
          <div className={notice}>
            <p><strong className="font-medium">{pendingLevel?.label}</strong> gives agents more freedom in every new chat. {pending && accessNotes[pending]}.</p>
            <div className="flex flex-wrap justify-end gap-2">
              <Button variant="quiet" size="sm" disabled={saving} onClick={() => setPending(undefined)}>Cancel<span className="sr-only"> access change</span></Button>
              <Button variant="accent" size="sm" disabled={saving} onClick={() => { if (pending) void applyPolicy(pending); }}>Use for new chats</Button>
            </div>
          </div>
        </Reveal>
      </div></SettingsGroup>
      {limits}
      <Devices api={api} terminalSettings={terminalSettings} onTerminalChanged={onTerminalChanged} pairRequests={pairRequests} />
      <SettingsGroup title="Studio">
        <SettingsRow icon={dark ? Moon : Sun} label="Appearance">
          <Segmented label="Appearance" value={dark ? 'dark' : 'light'} options={[{ value: 'light', label: 'Light' }, { value: 'dark', label: 'Dark' }]}
            onChange={(value) => { if ((value === 'dark') !== dark) onToggleDark(); }} />
        </SettingsRow>
        {onOrganization && <SettingsRow icon={Network} label="Organization" detail="Who reports to whom, and agent handoffs">
          <span ref={organization}><Button variant="quiet" size="sm" onClick={onOrganization}>Open<span className="sr-only"> organization</span></Button></span>
        </SettingsRow>}
        <SettingsRow icon={Server} label="Server" detail={<span className="break-all">{daemonOrigin.replace(/^https?:\/\//, '')} · {version ? `version ${version}` : 'version unavailable'}</span>}>
          <span className="flex items-center gap-2 text-body-sm text-[var(--ink-secondary)]">
            <span className={`h-2 w-2 rounded-full ${daemonConnection ? connectionDots[daemonConnection] : 'bg-[var(--ink-muted)]'}`} aria-hidden />
            {daemonConnection ? connectionLabels[daemonConnection] : 'Connection status unavailable'}
          </span>
        </SettingsRow>
        <UpdateRow u={update} />
      </SettingsGroup>
    </div>
  );
}
