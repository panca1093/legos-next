import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react';
import { invoke, isTauri } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { UpdateCard } from 'virtual:legos-design-system';
import { errorText } from '../../lib/client';
import { stopServer, type Answer, type RunningWork } from '../../lib/stopServer';
import { StopServerDialog, type StopPurpose } from './StopServerDialog';

const TRY_AGAIN = 10_000;
const NOTHING: RunningWork = { turns: 0, goals: 0, terminals: 0 };
type Question = { purpose: StopPurpose; running: RunningWork; error?: string; answer: (answer: Answer) => void };
type Waiting = { version: string; answer: (answer: 'stop' | 'cancel') => void };
type ServerState = { version: string | null; in_background: boolean };

/** Stops the server on this Mac for an update, a restart or a full quit, after asking about running work. */
export function useServerStop(): { stop: (purpose: StopPurpose) => Promise<boolean>; view: ReactNode } {
  const [question, setQuestion] = useState<Question>();
  const [waiting, setWaiting] = useState<Waiting>();
  const active = useRef(false);

  const stop = useCallback(async (purpose: StopPurpose) => {
    if (active.current) return false;
    active.current = true;
    const ask = (running: RunningWork, error?: string) => new Promise<Answer>((answer) => {
      setQuestion({ purpose, running, error, answer: (value) => { setQuestion(undefined); answer(value); } });
    });
    // Kept here, because a click can also come while the server is being asked again.
    let decided: 'stop' | 'cancel' | undefined;
    let wake = () => {};
    const decide = (value: 'stop' | 'cancel') => { decided = value; setWaiting(undefined); wake(); };
    const next = async () => {
      if (!decided) {
        setWaiting({ version: purpose.kind === 'quit' ? '' : purpose.version, answer: decide });
        await new Promise<void>((done) => { wake = done; window.setTimeout(done, TRY_AGAIN); });
      }
      return decided;
    };
    const request = (endWork: boolean, endTerminals: boolean) => invoke<RunningWork | null>('stop_server', { endWork, endTerminals });
    try {
      for (;;) {
        try {
          return await stopServer({ stop: request, ask, next });
        } catch (failure) {
          if (await ask(NOTHING, errorText(failure)) === 'cancel') return false;
        }
      }
    } finally {
      setWaiting(undefined);
      active.current = false;
    }
  }, []);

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
    void Promise.all([invoke<ServerState>('server_state'), invoke<string>('current_version')]).then(async ([server, version]) => {
      if (!server.version || server.version === version || !await stop({ kind: 'restart', version })) return;
      await invoke('start_server');
      window.location.reload();
    }).catch(() => undefined);
  }, [stop]);

  const view = <>
    {question && <StopServerDialog purpose={question.purpose} running={question.running} error={question.error}
      onStop={() => question.answer('stop')} onWait={() => question.answer('wait')} onClose={() => question.answer('cancel')} />}
    {waiting && <UpdateCard floating latest={waiting.version} phase="waiting"
      onUpdate={() => waiting.answer('stop')} onSkip={() => waiting.answer('cancel')} />}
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
