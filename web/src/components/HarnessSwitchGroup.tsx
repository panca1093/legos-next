import { useId, useState } from 'react';
import { Button, Status } from 'virtual:legos-design-system';
import type { Schema } from '../lib/client';

type HarnessState = Schema['HarnessState'];

const NAMES: Record<HarnessState['harness'], string> = {
  claude: 'Claude',
  codex: 'Codex',
  gemini: 'Gemini',
  pi: 'pi',
  antigravity: 'Antigravity',
};

const STATUS = {
  off: { label: 'Off', tone: 'queued', fill: 'bg-[var(--surface-2)]' },
  synced: { label: 'Synced', tone: 'done', fill: 'bg-[var(--ok-tint)]' },
  drift: { label: 'Drift', tone: 'needs', fill: 'bg-[var(--warn-tint)]' },
  unavailable: { label: 'Unavailable', tone: 'failed', fill: 'bg-[var(--danger-tint)]' },
  unsupported: { label: 'Not supported yet', tone: 'queued', fill: 'bg-[var(--surface-2)]' },
} as const;

interface Props {
  name: string;
  states: HarnessState[] | undefined;
  blockEnable?: boolean;
  onChange: (harness: HarnessState['harness'], enabled: boolean) => Promise<void>;
}

export function HarnessSwitchGroup({ name, states, blockEnable, onChange }: Props) {
  const groupId = useId();
  const [saving, setSaving] = useState(false);

  async function change(harness: HarnessState['harness'], enabled: boolean) {
    setSaving(true);
    try {
      await onChange(harness, enabled);
    } finally {
      setSaving(false);
    }
  }

  return (
    <div role="group" aria-label={`${name} harnesses`} className="mt-(--space-3) border-t border-[var(--line)] pt-(--space-3)">
      <div className="mb-(--space-2) text-[length:var(--type-label-size)] font-medium text-[var(--ink-2)]">
        Harness sync
      </div>
      <div className="flex flex-wrap items-center gap-(--space-2)">
        {states?.length ? states.map(({ harness, enabled, status }) => {
          const label = NAMES[harness];
          const chip = STATUS[status];
          const statusId = `${groupId}-${harness}`;
          return (
            <div key={harness} className="inline-flex flex-wrap items-center gap-(--space-2) rounded-[var(--ds-radius-radius-md)] border border-[var(--line)] px-(--space-2) py-(--space-1)">
              <button
                type="button"
                role="switch"
                aria-checked={enabled}
                aria-label={`Sync with ${label}`}
                aria-describedby={statusId}
                aria-disabled={saving || undefined}
                disabled={status === 'unsupported' || (blockEnable && !enabled)}
                onClick={() => { if (!saving) void change(harness, !enabled); }}
                className="inline-flex min-h-(--control-sm) items-center gap-(--space-1) text-[length:var(--type-label-size)] font-medium text-[var(--ink)] disabled:text-[var(--muted)] disabled:opacity-100!"
              >
                <span aria-hidden="true" className={`flex h-(--space-4) w-(--space-8) items-center rounded-[var(--ds-radius-radius-pill)] px-(--space-1) ${enabled ? 'justify-end bg-[var(--accent)]' : 'bg-[var(--line-strong)]'}`}>
                  <span className={`size-(--space-2) rounded-[var(--ds-radius-radius-pill)] ${enabled ? 'bg-[var(--on-accent)]' : 'bg-[var(--surface)]'}`} />
                </span>
                {label}
              </button>
              <span id={statusId} role="status" className={`inline-flex rounded-[var(--ds-radius-radius-pill)] px-(--space-2) ${chip.fill}`}>
                <Status state={chip.tone}>{chip.label}</Status>
              </span>
              {status === 'drift' && (
                <Button size="sm" disabled={saving || (blockEnable && enabled)} icon="refresh" onClick={() => void change(harness, enabled)}>
                  Re-sync {label}
                </Button>
              )}
            </div>
          );
        }) : <Status state="failed">Unavailable</Status>}
      </div>
    </div>
  );
}
