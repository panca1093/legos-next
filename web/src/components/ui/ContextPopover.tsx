import { useEffect, useRef, useState } from 'react';
import { ChevronRight } from 'lucide-react';
import { shortCount, type JobUsage } from '../../lib/tasks';
import './ContextPopover.css';

export type ContextJobRow = {
  id: string;
  title: string;
  agent: string;
  usage: JobUsage;
};

type Props = {
  /** Single conversation usage (session or agent chat). */
  usage?: JobUsage;
  /** Per-job rows on a task page (1 or more started jobs). */
  jobs?: ContextJobRow[];
  /** Task token limit and used tokens (when shown on a task page). */
  limit?: number | null;
  totalUsed?: number | null;
  /** Controlled open state for tests/previews; defaults to internal toggle. */
  defaultOpen?: boolean;
};

const PALETTE = ['ctx-c-blue', 'ctx-c-orange', 'ctx-c-teal', 'ctx-c-warn', 'ctx-c-indigo', 'ctx-c-muted'] as const;

const pctOf = (part: number, whole: number) => whole > 0 ? `${((part / whole) * 100) >= 10 ? Math.round((part / whole) * 100) : ((part / whole) * 100).toFixed(1).replace(/\.0$/, '')}%` : '—';

function BreakdownRows({ usage }: { usage: JobUsage }) {
  const total = usage.totalTokens ?? 0;
  const rows: { color: string; label: string; count: string; pct: string; unknown?: boolean; title?: string }[] = [
    {
      color: 'ctx-c-blue',
      label: 'Cached tokens',
      count: usage.cachedTokens != null ? shortCount(usage.cachedTokens) : '—',
      pct: usage.cache,
      unknown: !usage.cacheKnown,
      title: usage.cacheDetail,
    },
    {
      color: 'ctx-c-orange',
      label: 'Uncached input',
      count: usage.uncachedTokens != null ? shortCount(usage.uncachedTokens) : '—',
      pct: usage.uncachedTokens != null && total > 0 ? pctOf(usage.uncachedTokens, total) : 'unknown',
      unknown: usage.uncachedTokens == null,
    },
    {
      color: 'ctx-c-teal',
      label: 'Output',
      count: usage.outputTokens != null ? shortCount(usage.outputTokens) : '—',
      pct: usage.outputTokens != null && total > 0 ? pctOf(usage.outputTokens, total) : 'unknown',
      unknown: usage.outputTokens == null,
    },
  ];
  return <div className="ctx-list">
    {rows.map((row) => <div key={row.label} className="ctx-row" title={row.title}>
      <span className={`ctx-swatch ${row.color}`} aria-hidden />
      <span className="ctx-row-label">{row.label}</span>
      <span className="ctx-row-count" data-unknown={row.unknown || undefined}>{row.count}</span>
      <span className="ctx-row-pct" data-unknown={row.unknown || undefined}>{row.pct}</span>
    </div>)}
  </div>;
}

function ContextBar({ usage }: { usage: JobUsage }) {
  const pct = usage.contextPercent;
  if (pct == null || pct <= 0) return <div className="ctx-bar" aria-hidden />;
  const total = (usage.cachedTokens ?? 0) + (usage.uncachedTokens ?? 0) + (usage.outputTokens ?? 0);
  const segs = total > 0
    ? [
      { color: 'ctx-c-blue', width: (pct * (usage.cachedTokens ?? 0)) / total },
      { color: 'ctx-c-orange', width: (pct * (usage.uncachedTokens ?? 0)) / total },
      { color: 'ctx-c-teal', width: (pct * (usage.outputTokens ?? 0)) / total },
    ].filter(({ width }) => width > 0.2)
    : [{ color: 'ctx-c-blue', width: pct }];
  return <div className="ctx-bar" role="progressbar" aria-valuenow={pct} aria-valuemin={0} aria-valuemax={100} aria-label="Context used">
    {segs.map((seg, index) => <span key={seg.color} className={`ctx-seg ${seg.color}`} style={{ width: `${Math.min(100, seg.width)}%`, animationDelay: `${index * 45}ms` }} />)}
  </div>;
}

/** Compact capsule gauge pill that opens an animated Context/Tokens popover directly above it. */
export function ContextPopover({ usage, jobs, limit, totalUsed, defaultOpen = false }: Props) {
  const [open, setOpen] = useState(defaultOpen);
  const [expanded, setExpanded] = useState<string | null>(null);
  const rootRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    if (!open) return;
    const onPointer = (event: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(event.target as Node)) setOpen(false);
    };
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== 'Escape') return;
      setOpen(false);
      triggerRef.current?.focus();
    };
    document.addEventListener('mousedown', onPointer);
    document.addEventListener('keydown', onKey);
    return () => {
      document.removeEventListener('mousedown', onPointer);
      document.removeEventListener('keydown', onKey);
    };
  }, [open]);

  const multi = Boolean(jobs && jobs.length > 1);
  const single = usage || jobs?.[0]?.usage;
  const rowTotal = (jobs || []).reduce((sum, { usage: u }) => sum + (u.counted ?? 0), 0);
  const usedTotal = Math.max(totalUsed ?? 0, rowTotal);
  const limitPct = limit && limit > 0 ? Math.min(100, Math.round((usedTotal / limit) * 100)) : null;

  // Trigger capsule percentage: context % for chat / single-job, or task limit % for multi-job.
  const triggerPct = multi ? limitPct : (single?.contextPercent ?? limitPct);
  const tone = triggerPct == null ? 'unknown' : triggerPct >= 90 ? 'danger' : triggerPct >= 75 ? 'warn' : 'ok';
  const triggerTitle = multi
    ? `Tokens: ${usedTotal.toLocaleString()}${limit ? ` / ${limit.toLocaleString()} (${limitPct}%)` : ''} · ${jobs!.length} jobs`
    : single
      ? `Context: ${single.context} · Cache: ${single.cache} · Tokens: ${single.tokens}`
      : 'Context: unknown';

  return <div className="ctx-pop" ref={rootRef}>
    <button
      ref={triggerRef}
      type="button"
      className="ctx-trigger"
      data-ds-raw="compact context gauge capsule opening the context popover"
      aria-label={triggerTitle}
      title={triggerTitle}
      aria-haspopup="dialog"
      aria-expanded={open}
      onClick={() => setOpen((was) => !was)}
    >
      <span className="ctx-capsule" aria-hidden>
        <span className="ctx-capsule-fill" data-tone={tone} style={triggerPct != null ? { width: `${Math.max(0, Math.min(100, triggerPct))}%` } : undefined} />
      </span>
    </button>

    {open && <div className="ctx-panel" role="dialog" aria-label={multi ? 'Task tokens and context' : 'Context usage'}>
      {multi && jobs ? <>
        <header className="ctx-head">
          <h3>Context &amp; tokens</h3>
          <div className="ctx-summary">
            <strong>{limitPct != null ? `${limitPct}% of limit` : `${usedTotal.toLocaleString()} counted`}</strong>
            <span>{limit ? `${shortCount(usedTotal)} / ${shortCount(limit)}` : `${jobs.length} jobs`}</span>
          </div>
          {limit && limit > 0 ? <div className="ctx-bar" role="progressbar" aria-valuenow={limitPct ?? 0} aria-valuemin={0} aria-valuemax={100} aria-label="Task token limit used">
            {jobs.map((row, index) => {
              const share = row.usage.counted ? (row.usage.counted / limit) * 100 : 0;
              return share > 0.2 ? <span key={row.id} className={`ctx-seg ${PALETTE[index % PALETTE.length]}`} style={{ width: `${Math.min(100, share)}%`, animationDelay: `${index * 45}ms` }} /> : null;
            })}
          </div> : <div className="ctx-bar" aria-hidden />}
        </header>

        <div className="ctx-jobs">
          {jobs.map((row, index) => {
            const isOpen = expanded === row.id;
            const color = PALETTE[index % PALETTE.length];
            return <div key={row.id} className="ctx-job-item" data-job-usage={row.id}>
              <button
                type="button"
                className="ctx-job-btn"
                data-ds-raw="expandable job token usage row inside context popover"
                aria-expanded={isOpen}
                onClick={() => setExpanded(isOpen ? null : row.id)}
              >
                <span className="ctx-job-top">
                  <ChevronRight size={13} className="ctx-job-chev" aria-hidden />
                  <span className={`ctx-swatch ${color}`} aria-hidden />
                  <span className="ctx-job-name"><strong>{row.title}</strong><span>{row.agent}</span></span>
                  <span className="ctx-job-tok" data-unknown={!row.usage.tokensKnown || undefined}>{row.usage.tokens}</span>
                </span>
                <span className="ctx-job-sub">
                  <span title={row.usage.contextDetail} data-unknown={!row.usage.contextKnown || undefined}>Context {row.usage.context}</span>
                  <span title={row.usage.cacheDetail} data-unknown={!row.usage.cacheKnown || undefined}>Cache {row.usage.cache}</span>
                </span>
              </button>
              {isOpen && <div className="ctx-job-detail">
                <ContextBar usage={row.usage} />
                <BreakdownRows usage={row.usage} />
              </div>}
            </div>;
          })}
        </div>

        {limit != null && limit > 0 && <div className="ctx-list">
          <div className="ctx-row">
            <span className="ctx-swatch ctx-c-free" aria-hidden />
            <span className="ctx-row-label">Remaining limit</span>
            <span className="ctx-row-count">{shortCount(Math.max(0, limit - usedTotal))}</span>
            <span className="ctx-row-pct">{Math.max(0, 100 - (limitPct ?? 0))}%</span>
          </div>
        </div>}
      </> : single ? <>
        <header className="ctx-head">
          <h3>Context</h3>
          <div className="ctx-summary" title={single.contextDetail}>
            <strong>{single.contextPercent != null ? `${single.contextPercent}% used` : 'Context unknown'}</strong>
            <span data-unknown={!single.contextKnown || undefined}>{single.contextShort}</span>
          </div>
          <ContextBar usage={single} />
        </header>

        <BreakdownRows usage={single} />

        <div className="ctx-list">
          {single.freeContext != null && <div className="ctx-row">
            <span className="ctx-swatch ctx-c-free" aria-hidden />
            <span className="ctx-row-label">Free space</span>
            <span className="ctx-row-count">{shortCount(single.freeContext)}</span>
            <span className="ctx-row-pct">{single.freeContextPercent}%</span>
          </div>}
          <div className="ctx-row" data-job-usage={jobs?.[0]?.id}>
            <span className="ctx-swatch ctx-c-muted" aria-hidden />
            <span className="ctx-row-label">Tokens counted</span>
            <span className="ctx-row-count" data-unknown={!single.tokensKnown || undefined}>{single.tokens}</span>
            <span className="ctx-row-pct">{limitPct != null ? `${limitPct}%` : '—'}</span>
          </div>
          {limit != null && limit > 0 && <div className="ctx-row">
            <span className="ctx-swatch ctx-c-free" aria-hidden />
            <span className="ctx-row-label">Task limit</span>
            <span className="ctx-row-count">{shortCount(limit)}</span>
            <span className="ctx-row-pct">{Math.max(0, 100 - (limitPct ?? 0))}%</span>
          </div>}
        </div>
      </> : <header className="ctx-head">
        <h3>Context</h3>
        <div className="ctx-summary"><strong>Context unknown</strong><span>No turns yet</span></div>
      </header>}
    </div>}
  </div>;
}
