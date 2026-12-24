import { useEffect, useState } from 'react';
import { AlertCircle, ArrowDownToLine, Blocks, CheckCircle2, Loader2, RefreshCw, X } from 'lucide-react';
import { BTN, FOCUS } from './OnboardingV3';

export type UpdatePhase = 'current' | 'checking' | 'available' | 'installing' | 'restarting' | 'failed';

export interface AppUpdate {
  installed: string;
  latest: string;
  phase: UpdatePhase;
  progress: number;
  /** The version the user closed the card for; a newer one shows the card again. */
  skipped: string | null;
  check: () => void;
  install: () => void;
  skip: () => void;
}

const PHASES: UpdatePhase[] = ['current', 'available', 'installing', 'failed'];
const SKIPPED_KEY = 'legos.update.skipped';

/** Mock of the Tauri updater (check_update / install_update); `?update=<phase>` holds a state for screenshots. */
export function useAppUpdate(): AppUpdate {
  const param = new URLSearchParams(window.location.search).get('update') as UpdatePhase | null;
  const [phase, setPhase] = useState<UpdatePhase>(param && PHASES.includes(param) ? param : 'available');
  const [installed, setInstalled] = useState('0.2.5');
  const latest = '0.2.6';
  const [progress, setProgress] = useState(param === 'installing' ? 42 : 0);
  const [skipped, setSkipped] = useState<string | null>(() => (param ? null : localStorage.getItem(SKIPPED_KEY)));
  const held = param !== null;

  useEffect(() => {
    if (held || phase !== 'installing') return;
    if (progress >= 100) {
      setPhase('restarting');
      return;
    }
    const t = window.setTimeout(() => setProgress((p) => Math.min(100, p + 9)), 180);
    return () => window.clearTimeout(t);
  }, [held, phase, progress]);

  useEffect(() => {
    if (phase !== 'restarting') return;
    const t = window.setTimeout(() => {
      setInstalled(latest);
      setPhase('current');
    }, 1400);
    return () => window.clearTimeout(t);
  }, [phase]);

  return {
    installed,
    latest,
    phase,
    progress,
    skipped,
    check: () => {
      setPhase('checking');
      window.setTimeout(() => setPhase(installed === latest ? 'current' : 'available'), 900);
    },
    install: () => {
      setProgress(0);
      setPhase('installing');
    },
    skip: () => {
      localStorage.setItem(SKIPPED_KEY, latest);
      setSkipped(latest);
    },
  };
}

function Progress({ value }: { value: number }) {
  return (
    <div className="h-1 w-full overflow-hidden rounded-full bg-[var(--surface-3)]" role="progressbar" aria-valuenow={value} aria-valuemin={0} aria-valuemax={100}>
      <div className="h-full rounded-full bg-[var(--accent)] transition-all" style={{ width: `${value}%` }} />
    </div>
  );
}

function Body({ u }: { u: AppUpdate }) {
  if (u.phase === 'installing') {
    return (
      <div className="space-y-2">
        <p className="text-body-sm text-[var(--ink-2)]">Downloading {u.latest}… {u.progress}%</p>
        <Progress value={u.progress} />
      </div>
    );
  }
  if (u.phase === 'restarting') {
    return <p className="flex items-center gap-2 text-body-sm text-[var(--ink-2)]"><Loader2 className="h-3.5 w-3.5 animate-spin text-[var(--accent)]" /> Restarting Legos Studio…</p>;
  }
  if (u.phase === 'failed') {
    return <p className="text-body-sm text-[var(--ink-2)]">The download stopped. Check your connection, then try again.</p>;
  }
  return <p className="text-body-sm text-[var(--ink-2)]">Updating restarts the app and its local node. Running work pauses and picks up again after.</p>;
}

function title(u: AppUpdate) {
  if (u.phase === 'failed') return `Couldn't update to ${u.latest}`;
  if (u.phase === 'installing' || u.phase === 'restarting') return `Updating to ${u.latest}`;
  return `Legos Studio ${u.latest} is available`;
}

/** Floating card beside the app content; it stays across pages until the user updates or closes it for this version. */
export function UpdateCard({ u }: { u: AppUpdate }) {
  const visible = (u.phase === 'available' && u.skipped !== u.latest) || u.phase === 'installing' || u.phase === 'restarting' || u.phase === 'failed';
  if (!visible) return null;
  const busy = u.phase === 'installing' || u.phase === 'restarting';
  return (
    <aside
      role="status"
      aria-label="App update"
      className="animate-msg-rise fixed bottom-10 right-4 z-40 w-80 rounded-ds-md border border-[var(--line)] bg-[var(--surface)] p-4 shadow-[var(--shadow-pop)]"
    >
      <div className="flex items-start gap-3">
        <span className={`mt-1 shrink-0 ${u.phase === 'failed' ? 'text-[var(--danger)]' : 'text-[var(--accent)]'}`}>
          {u.phase === 'failed' ? <AlertCircle className="h-4 w-4" /> : <ArrowDownToLine className="h-4 w-4" />}
        </span>
        <div className="min-w-0 flex-1 space-y-3">
          <p className="text-heading text-[var(--ink)]">{title(u)}</p>
          <Body u={u} />
          {busy ? null : (
            <div className="flex flex-wrap items-center gap-2">
              <button type="button" className={BTN.accent} onClick={u.install}>
                {u.phase === 'failed' ? <><RefreshCw className="h-3.5 w-3.5" /> Retry</> : 'Update and restart'}
              </button>
            </div>
          )}
        </div>
        {busy ? null : (
          <button
            type="button"
            aria-label={`Skip ${u.latest}`}
            title={`Skip ${u.latest}; it stays in Settings`}
            onClick={u.skip}
            className={`flex h-control-sm w-control-sm shrink-0 items-center justify-center rounded-ds-sm text-[var(--muted)] hover:bg-[var(--surface-3)] hover:text-[var(--ink)] ${FOCUS}`}
          >
            <X className="h-3.5 w-3.5" />
          </button>
        )}
      </div>
    </aside>
  );
}

/** The same update in Settings: always shows the installed version, so closing the card never hides an update. */
export function UpdateRow({ u }: { u: AppUpdate }) {
  const busy = u.phase === 'installing' || u.phase === 'restarting';
  return (
    <section aria-label="Legos Studio version" className="space-y-3 px-1 py-3">
      <div className="flex flex-wrap items-center gap-3">
        <span className="grid h-8 w-8 shrink-0 place-items-center rounded-ds-sm bg-[var(--surface-subtle)] text-[var(--ink-secondary)]"><Blocks size={16} aria-hidden /></span>
        <div className="min-w-0 flex-1 basis-40">
          <h2 className="text-body font-medium text-[var(--ink)]">Legos Studio {u.installed}</h2>
          <p className="flex items-center gap-2 text-label text-[var(--ink-muted)]">
            {u.phase === 'current' ? <><CheckCircle2 className="h-3.5 w-3.5 text-[var(--ok)]" /> You're up to date</>
              : u.phase === 'checking' ? <><Loader2 className="h-3.5 w-3.5 animate-spin text-[var(--accent)]" /> Checking for updates…</>
              : u.phase === 'failed' ? <><AlertCircle className="h-3.5 w-3.5 text-[var(--danger)]" /> {title(u)}</>
              : busy ? title(u)
              : <><ArrowDownToLine className="h-3.5 w-3.5 text-[var(--accent)]" /> {u.latest} is available</>}
          </p>
        </div>
        {busy ? null : u.phase === 'current' || u.phase === 'checking' ? (
          <button type="button" className={BTN.quietSm} disabled={u.phase === 'checking'} onClick={u.check}>Check for updates</button>
        ) : (
          <button type="button" className={BTN.accentSm} onClick={u.install}>{u.phase === 'failed' ? 'Retry' : 'Update and restart'}</button>
        )}
      </div>
      {busy || u.phase === 'failed' ? <Body u={u} /> : null}
    </section>
  );
}
