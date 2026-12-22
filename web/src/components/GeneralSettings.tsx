import { useEffect, useId, useRef, useState, type ReactNode } from 'react';
import { Button } from 'virtual:legos-design-system';
import { ACCESS_LEVELS, type AccessLevel } from '../lib/accessLevels';
import { errorText, type Client, type Schema } from '../lib/client';
import { UpdateRow, type AppUpdate } from './AppUpdate';
import { PairRequestPrompt, type usePendingPairRequests } from './PairRequestPrompt';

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

const section = 'space-y-3 border-t border-[var(--border-subtle)] pt-4';
const heading = 'text-heading font-semibold';
const muted = 'text-body-sm text-[var(--ink-muted)]';
const warning = 'space-y-2 rounded-ds-sm border border-[var(--border-strong)] bg-[var(--surface-subtle)] p-3 text-body-sm';
const connectionLabels = { connecting: 'Connecting', connected: 'Connected', offline: 'Offline' } as const;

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

function Devices({ api, terminalSettings, onTerminalChanged, pairRequests }:
  Pick<GeneralSettingsProps, 'api' | 'terminalSettings' | 'onTerminalChanged' | 'pairRequests'>) {
  const [revokingId, setRevokingId] = useState<string>();
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState('');
  const devices = terminalSettings?.devices.filter((device) => device.id && !device.revoked_at) ?? [];
  const revoking = devices.find((device) => device.id === revokingId);
  const canRevoke = (device: Schema['Device']) => terminalSettings?.canGrant || device.id === terminalSettings?.currentDeviceId;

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

  return (
    <section className={section} aria-label="Terminal permissions">
      <h3 className={heading}>Devices and terminal</h3>
      <p className={muted}>The node and the paired device must both allow terminal access. Turning either gate off closes affected terminals.</p>
      {error && <p role="alert" className="text-body-sm text-[var(--danger)]">{error}</p>}
      {!terminalSettings ? <p className={muted}>Device and terminal status unavailable.</p> : <>
        <div className="divide-y divide-[var(--border-subtle)]">
          <Row label="Terminal on this node" detail={`${terminalSettings.enabled ? 'Enabled' : 'Disabled'} · ${terminalSettings.remote ? 'Remote' : 'Local'} daemon`}>
            <input type="checkbox" className="settings-checkbox" aria-label="Enable terminals on this node"
              checked={terminalSettings.enabled}
              disabled={saving || (!terminalSettings.enabled && (!terminalSettings.canGrant || terminalSettings.remote))}
              onChange={(event) => void updateTerminal(event.target.checked)} />
          </Row>
          {devices.map((device) => {
            const permitted = device.permissions?.includes('terminal') ?? false;
            const terminalStatus = permitted
              ? terminalSettings.enabled ? 'Terminal access enabled' : 'Permission granted, node disabled'
              : 'Terminal permission off';
            return (
              <Row key={device.id} label={`${device.name}${device.id === terminalSettings.currentDeviceId ? ' (this device)' : ''}`}
                detail={device.platform ? `${terminalStatus} · ${device.platform}` : terminalStatus}>
                <div className="flex flex-wrap items-center gap-2">
                  <input type="checkbox" className="settings-checkbox" aria-label={`Terminal permission for ${device.name}`}
                    checked={permitted} disabled={saving || !terminalSettings.canGrant}
                    onChange={(event) => void updateTerminal(event.target.checked, device.id)} />
                  <Button variant="quiet" disabled={saving || !canRevoke(device)} onClick={() => setRevokingId(device.id)}>
                    Revoke<span className="sr-only"> {device.name}</span>
                  </Button>
                </div>
              </Row>
            );
          })}
        </div>
        {revoking && revokingId && (
          <div className={warning}>
            <p>Revoke {revoking.name}? This disconnects the device and closes its terminals.</p>
            <div className="flex flex-wrap gap-2">
              <Button variant="quiet" disabled={saving} onClick={() => setRevokingId(undefined)}>Cancel revocation</Button>
              <Button variant="danger" disabled={saving || !canRevoke(revoking)} onClick={() => void revokeDevice(revokingId)}>Confirm revocation</Button>
            </div>
          </div>
        )}
        {!terminalSettings.canGrant && (
          <p className={muted}>This device lacks permission to grant terminal access or approve pairing.</p>
        )}
        {terminalSettings.remote && !terminalSettings.enabled && (
          <p className={muted}>Enable terminals on the remote host with <code className="break-words font-mono">studio config set terminal.enabled true</code>.</p>
        )}
        {terminalSettings.canGrant && <PairRequestPrompt api={api} items={pairRequests.items}
          onResolved={(id) => { pairRequests.remove(id); void onTerminalChanged(); }} onFailed={() => void pairRequests.reload()} />}
      </>}
    </section>
  );
}

export function GeneralSettings({
  api, daemonOrigin, daemonConnection, update, dark, onToggleDark, returnToOrganization, onOrganization,
  policy, onPolicyChange, limits, terminalSettings, onTerminalChanged, pairRequests,
}: GeneralSettingsProps) {
  const organization = useRef<HTMLElement>(null);
  useEffect(() => { if (returnToOrganization) organization.current?.querySelector('button')?.focus(); }, [returnToOrganization]);
  const policyId = useId();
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

  const description = (value: AccessLevel) => ACCESS_LEVELS.find((level) => level.id === value)?.desc;
  async function applyPolicy(next: AccessLevel) {
    setSaving(true);
    try {
      if (await onPolicyChange(next)) setPending(undefined);
    } finally {
      setSaving(false);
    }
  }

  return (
    <div role="region" aria-label="General" className="space-y-6 text-[var(--ink)]">
      <section className={section}>
        <h3 className={heading}>Workspace defaults</h3>
        <p className={muted}>Chats can override the default. A goal inherits the policy of its starting chat.</p>
        <Row label={<label htmlFor={policyId}>Chat access</label>} detail={description(policy)}>
          <select id={policyId} className="max-w-full rounded-ds-sm border border-[var(--border-strong)] bg-[var(--surface)] p-2 text-body-sm focus-visible:outline-2 focus-visible:outline-[var(--accent)]"
            value={pending ?? policy} disabled={saving} aria-describedby={`${policyId}-details`}
            onChange={(event) => {
              const next = event.target.value as AccessLevel;
              if (ACCESS_LEVELS.findIndex(({ id }) => id === next) > ACCESS_LEVELS.findIndex(({ id }) => id === policy)) {
                setPending(next);
              } else {
                setPending(undefined);
                if (next !== policy) void applyPolicy(next);
              }
            }}>
            {ACCESS_LEVELS.map(({ id, label }) => <option key={id} value={id}>{label}</option>)}
          </select>
        </Row>
        <ul id={`${policyId}-details`} className={muted}>
          {ACCESS_LEVELS.map(({ id, label, desc }) => <li key={id}><strong className="font-medium">{label}</strong> · {desc}</li>)}
          <li>Engines that lack read-only mode ask before each change in Plan.</li>
        </ul>
        {pending && (
          <div className={warning}>
            <p>{description(pending)}. Apply this broader default to new chats?</p>
            <div className="flex flex-wrap gap-2">
              <Button variant="quiet" disabled={saving} onClick={() => setPending(undefined)}>Cancel access change</Button>
              <Button variant="accent" disabled={saving} onClick={() => void applyPolicy(pending)}>Confirm access change</Button>
            </div>
          </div>
        )}
        <div className="divide-y divide-[var(--border-subtle)]">
          <Row label="Auto-save space memory" detail="Unavailable · Runtime support is unverified." />
          <Row label="Clean up worktrees after PR" detail="Unavailable · Runtime support is unverified." />
        </div>
      </section>
      {limits}
      <Devices api={api} terminalSettings={terminalSettings} onTerminalChanged={onTerminalChanged} pairRequests={pairRequests} />
      <section className={section}>
        <h3 className={heading}>This device</h3>
        <Row label="Studio theme" detail={dark ? 'Dark' : 'Light'}>
          <Button variant="quiet" onClick={onToggleDark}>Switch to {dark ? 'light' : 'dark'}</Button>
        </Row>
      </section>
      {onOrganization && <section ref={organization} className={section}>
        <h3 className={heading}>Organization</h3>
        <Row label="Org chart and A2A" detail="Reporting lines, delegation and agent handoffs.">
          <Button variant="quiet" onClick={onOrganization}>View organization</Button>
        </Row>
      </section>}
      <section className={section} aria-label="System">
        <h3 className={heading}>System</h3>
        <Row label="Daemon address" detail={<span className="break-all">{daemonOrigin}</span>} />
        <Row label="Connection" detail={daemonConnection ? connectionLabels[daemonConnection] : 'Connection status unavailable'} />
        <Row label="Daemon version" detail={version ?? 'Version unavailable'} />
        <UpdateRow u={update} />
      </section>
    </div>
  );
}
