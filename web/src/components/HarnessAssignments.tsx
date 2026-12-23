import { useEffect, useId, useRef, useState } from 'react';
import { Button, Status } from 'virtual:legos-design-system';
import { errorText, type Schema } from '../lib/client';
import { HARNESS_NAMES } from './CapabilitiesSettings';

type HarnessState = Schema['HarnessState'];
type Operation = 'install' | 'remove' | 're-sync' | 'cleanup';
type Review = { state: HarnessState; operation: Operation; target: string; action: HTMLElement | null };

const STATUS = {
  off: { label: 'Off', tone: 'queued' },
  synced: { label: 'Synced', tone: 'done' },
  drift: { label: 'Drift · managed entry changed', tone: 'needs' },
  unavailable: { label: 'Unavailable', tone: 'failed' },
  unsupported: { label: 'Unsupported', tone: 'queued' },
} as const;

function actionLabel(operation: Operation, target: string) {
  switch (operation) {
    case 'install': return `Install in ${target}`;
    case 'remove': return `Remove from ${target}`;
    case 're-sync': return `Re-sync ${target}`;
    case 'cleanup': return `Retry cleanup in ${target}`;
  }
}

interface Props {
  name: string;
  states: HarnessState[] | undefined;
  kind?: 'server' | 'skill';
  blockEnable?: boolean;
  enableBlockedReason?: string;
  onChange: (harness: HarnessState['harness'], enabled: boolean) => Promise<void>;
}

export function HarnessAssignments({ name, states, kind = 'server', blockEnable, enableBlockedReason, onChange }: Props) {
  const reviewId = useId();
  const reviewHeading = useRef<HTMLHeadingElement>(null);
  const [review, setReview] = useState<Review>();
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState('');
  const entry = kind === 'server' ? 'shared Studio proxy' : 'Studio-managed skill';
  const latest = states?.find((state) => state.harness === review?.state.harness);
  const stale = review && (latest?.enabled !== review.state.enabled || latest?.status !== review.state.status);
  const enabling = review?.operation === 'install' || review?.operation === 're-sync';

  useEffect(() => { if (review) reviewHeading.current?.focus(); }, [review]);

  async function confirm() {
    if (!review || stale || saving || (enabling && blockEnable)) return;
    setSaving(true);
    setError('');
    try {
      await onChange(review.state.harness, enabling);
      setReview(undefined);
    } catch (reason) {
      setError(errorText(reason));
    } finally {
      setSaving(false);
    }
  }

  const effects = {
    install: `Add a ${entry} for ${name} in the selected harness.`,
    remove: `Remove the ${entry} for ${name} from the selected harness. The Studio resource stays available in Studio.`,
    're-sync': `Replace the changed Studio-managed entry for ${name} if Studio can verify ownership.`,
    cleanup: `Retry removing the ${entry} for ${name}. The installation stays off.`,
  };

  return (
    <div role="group" aria-label={`${name} harnesses`} className="space-y-3">
      <p className="text-body-sm text-[var(--ink-secondary)]">
        {kind === 'server' ? 'A shared Studio proxy gives the harness access outside the session gateway. Native originals remain independent.' : 'Harness installation delivers an enabled text skill outside Studio. Native originals remain independent.'}
      </p>
      {blockEnable && enableBlockedReason ? <p className="text-body-sm text-[var(--ink-muted)]">{enableBlockedReason}</p> : null}
      {states?.length ? states.map((state) => {
        const { harness, enabled, status } = state;
        const target = HARNESS_NAMES[harness];
        const chip = STATUS[status];
        const operations: Operation[] = status === 'drift'
          ? enabled ? ['remove', 're-sync'] : ['cleanup']
          : [enabled ? 'remove' : 'install'];
        const canManage = status !== 'unsupported' && (status !== 'unavailable' || enabled);
        return (
          <div key={harness} role="group" aria-label={target} className="flex flex-wrap items-center justify-between gap-2 border-t border-[var(--border-subtle)] pt-3">
            <div>
              <h4 className="text-body font-semibold">{target}</h4>
              <div role="status"><Status state={chip.tone}>{status === 'drift' && !enabled ? 'Drift · cleanup pending' : chip.label}</Status></div>
            </div>
            {canManage ? (
              <div className="flex flex-wrap gap-2">
                {operations.map((operation) => (
                  <Button key={operation} size="sm" variant={operation === 're-sync' || operation === 'cleanup' ? 'accent' : 'quiet'}
                    disabled={saving || (blockEnable && (operation === 'install' || operation === 're-sync'))}
                    onClick={() => {
                      setError('');
                      setReview({ state, operation, target, action: document.activeElement instanceof HTMLElement ? document.activeElement : null });
                    }}>
                    {actionLabel(operation, target)}
                  </Button>
                ))}
              </div>
            ) : null}
          </div>
        );
      }) : <Status state="failed">Harness status unavailable</Status>}
      <p className="text-body-sm text-[var(--ink-muted)]">OpenCode, Kimi and Copilot support discovery only. Installation is unavailable.</p>
      {review ? (
        <section aria-labelledby={reviewId} className="space-y-2 rounded-ds-md border border-[var(--border-subtle)] p-3">
          <h4 id={reviewId} tabIndex={-1} ref={reviewHeading} className="text-body font-semibold">{actionLabel(review.operation, review.target)}</h4>
          <p className="text-body-sm text-[var(--ink-secondary)]">{effects[review.operation]} Other harness entries and native originals stay in place.</p>
          {stale ? <p role="status" className="text-body-sm text-[var(--warn)]">The installation status changed. Review the current action before confirming.</p> : null}
          {error ? <p role="alert" className="text-body-sm text-[var(--danger)]">{error}</p> : null}
          <div className="flex justify-end gap-2">
            <Button variant="quiet" disabled={saving} onClick={() => { setReview(undefined); review.action?.focus(); }}>Cancel</Button>
            <Button variant="accent" disabled={saving || stale || (enabling && blockEnable)} onClick={() => void confirm()}>Confirm</Button>
          </div>
        </section>
      ) : null}
    </div>
  );
}
