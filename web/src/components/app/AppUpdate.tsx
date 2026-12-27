import { useCallback, useEffect, useRef, useState } from 'react';
import { invoke, isTauri } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { AlertCircle, ArrowDownToLine, Blocks, CheckCircle2, Loader2, Server } from 'lucide-react';
import { Button, UpdateCard } from 'virtual:legos-design-system';
import { checkDue } from '../../lib/updateSchedule';
import type { StopPurpose } from './StopServerDialog';
import { useInBackground } from './useServerStop';
import { SettingsRow } from '../ui/SettingsControls';

export type UpdatePhase = 'current' | 'checking' | 'available' | 'installing' | 'stopping' | 'restarting' | 'failed';
export type UpdateFailureKind = 'check' | 'install';

export interface AppUpdate {
  supported: boolean;
  installed: string;
  latest: string | null;
  phase: UpdatePhase;
  failedKind: UpdateFailureKind | null;
  error: string | null;
  progress: number;
  /** The version the user closed the card for; a newer one shows the card again. */
  skipped: string | null;
  check: () => void;
  install: () => void;
  skip: () => void;
}

const SKIPPED_KEY = 'legos.update.skipped';

function readSkipped(): string | null {
  try {
    return localStorage.getItem(SKIPPED_KEY);
  } catch {
    return null;
  }
}

const isBusy = (phase: UpdatePhase) => phase === 'installing' || phase === 'stopping' || phase === 'restarting';

function errorText(cause: unknown): string {
  if (cause instanceof Error && cause.message) return cause.message;
  if (typeof cause === 'string' && cause.trim()) return cause.trim();
  return 'Unknown updater error';
}

export function useAppUpdate(stopServer: (purpose: StopPurpose) => Promise<boolean>): AppUpdate {
  const supported = isTauri();
  const [installed, setInstalled] = useState('');
  const [latest, setLatest] = useState<string | null>(null);
  const [phase, setPhase] = useState<UpdatePhase>('current');
  const [failedKind, setFailedKind] = useState<UpdateFailureKind | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [progress, setProgress] = useState(0);
  const [skipped, setSkipped] = useState<string | null>(readSkipped);
  const phaseRef = useRef(phase);
  phaseRef.current = phase;
  const latestRef = useRef(latest);
  latestRef.current = latest;
  const failedKindRef = useRef(failedKind);
  failedKindRef.current = failedKind;
  const lastCheck = useRef(0);
  const checkFailed = useRef(false);

  // `asked` is the button; the other checks run by themselves and stay quiet unless there is news.
  const runCheck = useCallback((asked: boolean) => {
    const busy = () => isBusy(phaseRef.current);
    lastCheck.current = Date.now();
    if (asked) {
      setFailedKind(null);
      setError(null);
      setPhase('checking');
    }
    invoke<string | null>('check_update')
      .then((version) => {
        checkFailed.current = false;
        if (busy()) return;
        // Keep the reason an update did not install until there is a different one to offer.
        if (!asked && failedKindRef.current === 'install' && version === latestRef.current) return;
        setFailedKind(null);
        setError(null);
        setLatest(version);
        setPhase(version ? 'available' : 'current');
      })
      .catch((cause) => {
        checkFailed.current = true;
        // A check nobody asked for never hides an update that was already found.
        if (busy() || (!asked && latestRef.current)) return;
        setFailedKind('check');
        setError(errorText(cause));
        setPhase('failed');
      });
  }, []);

  useEffect(() => {
    if (!supported) return;
    let alive = true;
    invoke<string>('current_version')
      .then((version) => {
        if (alive && version) setInstalled(version);
      })
      .catch(() => {});
    runCheck(false);
    const checkIfDue = (focused: boolean) => {
      if (checkDue({ now: Date.now(), last: lastCheck.current, failed: checkFailed.current, focused })) runCheck(false);
    };
    // A short tick against the clock, so a timer that slept with the Mac still catches up.
    const timer = window.setInterval(() => checkIfDue(false), 60_000);
    const onFocus = () => checkIfDue(true);
    window.addEventListener('focus', onFocus);
    return () => {
      alive = false;
      window.clearInterval(timer);
      window.removeEventListener('focus', onFocus);
    };
  }, [supported, runCheck]);

  const check = useCallback(() => {
    if (!supported) return;
    if (phaseRef.current === 'checking' || isBusy(phaseRef.current)) return;
    runCheck(true);
  }, [supported, runCheck]);

  const install = useCallback(() => {
    if (!supported) return;
    const target = latestRef.current;
    if (!target || isBusy(phaseRef.current)) return;
    setProgress(0);
    setFailedKind(null);
    setError(null);
    setPhase('installing');
    if (skipped === target) {
      try {
        localStorage.removeItem(SKIPPED_KEY);
      } catch {
        // Ignore storage errors in restricted environments.
      }
      setSkipped(null);
    }
    void (async () => {
      const unlistenProgress = await listen<number>('update-progress', (event) => {
        if (typeof event.payload === 'number') setProgress(Math.max(0, Math.min(100, event.payload)));
      }).catch(() => undefined);
      const unlistenRestart = await listen('update-restarting', () => {
        setProgress(100);
        setPhase('restarting');
      }).catch(() => undefined);
      try {
        await invoke('download_update');
        setPhase('stopping');
        if (!await stopServer({ kind: 'update', version: target })) {
          setPhase('available');
          return;
        }
        // Ends with the new app in front and this one gone.
        await invoke('install_update').catch(async (cause) => {
          const dead = await invoke('start_server').then(() => '', (why) => ` The server did not start again: ${errorText(why)}`);
          throw errorText(cause) + dead;
        });
      } catch (cause) {
        setFailedKind('install');
        setError(errorText(cause));
        setPhase('failed');
      } finally {
        unlistenProgress?.();
        unlistenRestart?.();
      }
    })();
  }, [supported, skipped, stopServer]);

  const skip = useCallback(() => {
    const target = latestRef.current;
    if (!target) return;
    try {
      localStorage.setItem(SKIPPED_KEY, target);
    } catch {
      // Ignore storage errors in restricted environments.
    }
    setSkipped(target);
  }, []);

  return { supported, installed, latest, phase, failedKind, error, progress, skipped, check, install, skip };
}

/** Floating card beside the app content; stays across pages until the user updates or closes it for this version. */
export function AppUpdateCard({ u }: { u: AppUpdate }) {
  const installFailed = u.phase === 'failed' && u.failedKind === 'install';
  const visible =
    u.supported &&
    Boolean(u.latest) &&
    (u.phase === 'installing' ||
      u.phase === 'restarting' ||
      ((u.phase === 'available' || u.phase === 'checking' || installFailed) && u.skipped !== u.latest));
  if (!visible || !u.latest) return null;
  const phase = u.phase === 'installing' || u.phase === 'restarting' ? u.phase : installFailed ? 'failed' : 'available';
  if (installFailed && u.error) {
    return (
      <div className="fixed right-4 bottom-10 z-40 flex flex-col gap-2">
        <UpdateCard
          floating={false}
          className="shadow-[var(--shadow-pop)]"
          latest={u.latest}
          phase="failed"
          progress={u.progress}
          onUpdate={u.install}
          onSkip={u.skip}
        />
        <p
          role="alert"
          className="w-[320px] break-words rounded-ds-md border border-[var(--danger)] bg-[var(--surface)] px-4 py-2 text-mono-sm text-[var(--danger)] shadow-[var(--shadow-pop)]"
        >
          {u.error}
        </p>
      </div>
    );
  }
  return (
    <UpdateCard
      floating
      latest={u.latest}
      phase={phase}
      progress={u.progress}
      onUpdate={u.install}
      onSkip={u.skip}
    />
  );
}

function UpdateProgress({ value }: { value: number }) {
  return (
    <div
      className="h-1 w-full overflow-hidden rounded-full bg-[var(--surface-3)]"
      role="progressbar"
      aria-valuenow={value}
      aria-valuemin={0}
      aria-valuemax={100}
    >
      <div className="h-full rounded-full bg-[var(--accent)] transition-all" style={{ width: `${value}%` }} />
    </div>
  );
}

function UpdateDetail({ u }: { u: AppUpdate }) {
  if (u.phase === 'installing' && u.latest) {
    return (
      <div className="space-y-2">
        <p className="text-body-sm text-[var(--ink-2)]">Downloading {u.latest}… {u.progress}%</p>
        <UpdateProgress value={u.progress} />
      </div>
    );
  }
  if (u.phase === 'stopping') return <p className="text-body-sm text-[var(--ink-2)]">Ready. Waiting for the server to stop.</p>;
  if (u.phase === 'restarting') {
    return (
      <p className="flex items-center gap-2 text-body-sm text-[var(--ink-2)]">
        <Loader2 className="h-3.5 w-3.5 animate-spin text-[var(--accent)]" aria-hidden /> Restarting Legos Studio…
      </p>
    );
  }
  if (u.phase === 'failed') {
    const isInstall = u.failedKind === 'install' && Boolean(u.latest);
    return (
      <div className="space-y-1">
        <p className="text-body-sm text-[var(--ink-2)]">
          {isInstall
            ? 'The update did not finish. Try again or check the error below.'
            : "Couldn't reach the update server. Check your connection, then try again."}
        </p>
        {u.error ? (
          <p role="alert" className="break-words text-mono-sm text-[var(--danger)]">
            {u.error}
          </p>
        ) : null}
      </div>
    );
  }
  return null;
}

/** The same update in Settings: always shows the installed version, so closing the card never hides an update. */
export function UpdateRow({ u }: { u: AppUpdate }) {
  const inBackground = useInBackground();
  if (!u.supported) {
    return (
      <section aria-label="Legos Studio version">
        <SettingsRow icon={Blocks} label="Legos Studio" detail="Running in the browser. App updates are managed in the Legos Studio desktop app." />
      </section>
    );
  }

  const busy = isBusy(u.phase);
  const installFailed = u.phase === 'failed' && u.failedKind === 'install' && Boolean(u.latest);
  const checkFailed = u.phase === 'failed' && !installFailed;
  const failedTitle = installFailed ? `Couldn't update to ${u.latest}` : "Couldn't check for updates";
  const busyTitle = u.latest ? `Updating to ${u.latest}` : 'Updating…';

  return (
    <section aria-label="Legos Studio version">
      <SettingsRow icon={Blocks} label={u.installed ? `Legos Studio ${u.installed}` : 'Legos Studio'} detail={
        <span className="flex items-center gap-2 text-label">
          {u.phase === 'current' ? (
            <><CheckCircle2 className="h-3.5 w-3.5 text-[var(--ok)]" aria-hidden /> You're up to date</>
          ) : u.phase === 'checking' ? (
            <><Loader2 className="h-3.5 w-3.5 animate-spin text-[var(--accent)]" aria-hidden /> Checking for updates…</>
          ) : u.phase === 'failed' ? (
            <><AlertCircle className="h-3.5 w-3.5 text-[var(--danger)]" aria-hidden /> {failedTitle}</>
          ) : busy ? (
            busyTitle
          ) : (
            <><ArrowDownToLine className="h-3.5 w-3.5 text-[var(--accent)]" aria-hidden /> {u.latest} is available</>
          )}
        </span>
      }>
        {busy ? null : u.phase === 'current' || u.phase === 'checking' || checkFailed ? (
          <Button variant="quiet" size="sm" disabled={u.phase === 'checking'} onClick={u.check}>
            Check for updates
          </Button>
        ) : (
          <Button variant="accent" size="sm" icon={installFailed ? 'refresh' : undefined} onClick={u.install}>
            {installFailed ? 'Retry' : 'Update and restart'}
          </Button>
        )}
      </SettingsRow>
      {busy || u.phase === 'failed' ? <div className="px-1 pb-3"><UpdateDetail u={u} /></div> : null}
      {inBackground === undefined ? null : <SettingsRow icon={Server} label="Background work"
        detail={inBackground ? 'Goes on after you quit Studio' : 'Stops when you quit Studio'} />}
    </section>
  );
}
