import { useCallback, useEffect, useMemo, useState, type ReactNode } from 'react';
import { invoke, isTauri } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { Button, UpdateCard } from 'virtual:legos-design-system';
import { matchServer, notStarted, serverStopper, type Answer, type RunningWork } from '../../lib/stopServer';
import { StopServerDialog, type StopPurpose } from './StopServerDialog';

const TRY_AGAIN = 10_000;
type Question = { purpose: StopPurpose; running: RunningWork; error?: string; answer: (answer: Answer) => void };
type Waiting = { version: string; decide: (answer: 'stop' | 'cancel') => void };
type ServerState = { version: string | null; in_background: boolean };

/** Stops the server on this Mac for an update, a restart or a full quit, after asking about running work. */
export function useServerStop(): { stop: (purpose: StopPurpose) => Promise<boolean>; view: ReactNode } {
  const [question, setQuestion] = useState<Question>();
  const [waiting, setWaiting] = useState<Waiting>();
  const [problem, setProblem] = useState<string>();
  const [starting, setStarting] = useState(false);

  const stop = useMemo(() => serverStopper<StopPurpose>({
    // After an update or a restart the terminals are there again, if a host holds them.
    stop: (purpose, mayEnd, endTerminals) => invoke<RunningWork | null>('stop_server', { mayEnd, endTerminals, keepTerminals: purpose.kind !== 'quit' }),
    ask: (purpose, running, error) => new Promise((answer) => {
      setQuestion({ purpose, running, error, answer: (value) => { setQuestion(undefined); answer(value); } });
    }),
    waiting: (purpose, decide) => setWaiting(decide && { version: purpose.kind === 'quit' ? '' : purpose.version, decide }),
    pause: () => new Promise((done) => { window.setTimeout(done, TRY_AGAIN); }),
  }), []);

  useEffect(() => {
    if (!isTauri()) return;
    const unlisten = listen('quit-and-stop', () => {
      void stop({ kind: 'quit' }).then((stopped) => { if (stopped) void invoke('quit_app'); });
    });
    return () => { void unlisten.then((off) => off()); };
  }, [stop]);

  // An app that was replaced by hand can meet a server of another version.
  useEffect(() => {
    if (!isTauri()) return;
    void invoke<string>('current_version').then((version) => matchServer({
      version, state: () => invoke<ServerState>('server_state'), stop: () => stop({ kind: 'restart', version }),
      start: () => invoke('start_server'), reload: () => window.location.reload(),
    })).then(setProblem, () => undefined);
  }, [stop]);

  const startAgain = useCallback(async () => {
    setStarting(true);
    try {
      await invoke('start_server');
      window.location.reload();
    } catch (failure) {
      setProblem(notStarted(failure));
      setStarting(false);
    }
  }, []);

  const view = <>
    {question && <StopServerDialog purpose={question.purpose} running={question.running} error={question.error}
      onStop={() => question.answer('stop')} onWait={() => question.answer('wait')} onClose={() => question.answer('cancel')} />}
    {waiting && <UpdateCard floating latest={waiting.version} phase="waiting"
      onUpdate={() => waiting.decide('stop')} onSkip={() => waiting.decide('cancel')} />}
    {problem && <div role="alert" className="fixed right-4 top-16 z-60 w-[320px] space-y-3 rounded-ds-md border border-[var(--danger)] bg-[var(--surface)] p-4 shadow-[var(--shadow-pop)]">
      <p className="break-words text-body-sm text-[var(--ink)]">{problem}</p>
      <div className="flex gap-2">
        <Button variant="accent" size="sm" disabled={starting} onClick={() => void startAgain()}>{starting ? 'Starting…' : 'Start the server'}</Button>
        <Button variant="ghost" size="sm" disabled={starting} onClick={() => setProblem(undefined)}>Close</Button>
      </div>
    </div>}
  </>;
  return { stop, view };
}

/** Whether work goes on after the app quits; undefined outside the app. */
export function useInBackground() {
  const [inBackground, setInBackground] = useState<boolean>();
  useEffect(() => {
    if (isTauri()) invoke<ServerState>('server_state').then((server) => setInBackground(server.in_background)).catch(() => undefined);
  }, []);
  return inBackground;
}
