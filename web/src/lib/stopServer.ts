export type RunningWork = { turns: number; goals: number; terminals: number };
export type Answer = 'stop' | 'wait' | 'cancel';

/** Asks the server to stop. Answers what still runs when it needs consent first, or null when it stopped. */
type Stop = (endWork: boolean, endTerminals: boolean) => Promise<RunningWork | null>;

/**
 * Stops the server without ending work unasked. True once it stopped, false when the owner changed their mind.
 * `next` waits for the next try, and answers earlier when the owner decides while waiting.
 */
export async function stopServer({ stop, ask, next }: {
  stop: Stop;
  ask: (running: RunningWork) => Promise<Answer>;
  next: () => Promise<Exclude<Answer, 'wait'> | undefined>;
}): Promise<boolean> {
  let running = await stop(false, false);
  while (running) {
    const answer = await ask(running);
    if (answer === 'cancel') return false;
    if (answer === 'wait') return waitForWork();
    // Only what the question showed may end. Anything newer is asked about again.
    running = await stop(running.turns + running.goals > 0, running.terminals > 0);
  }
  return true;

  async function waitForWork() {
    let decided: Exclude<Answer, 'wait'> | undefined;
    while (await stop(decided === 'stop', true)) {
      decided = await next();
      if (decided === 'cancel') return false;
    }
    return true;
  }
}

const NOTHING: RunningWork = { turns: 0, goals: 0, terminals: 0 };

/** Rejections of the app shell are plain strings. */
const reason = (failure: unknown) => failure instanceof Error ? failure.message : String(failure);

export const notStarted = (failure: unknown) => `The server does not start: ${reason(failure)}`;

/** One stop at a time: a new purpose takes over from one that waits for work, but not from an open question. */
export function serverStopper<Purpose>({ stop, ask, waiting, pause }: {
  stop: Stop;
  ask: (purpose: Purpose, running: RunningWork, error?: string) => Promise<Answer>;
  /** Shows that the stop waits, with what the owner can still decide; undefined when it no longer waits. */
  waiting: (purpose: Purpose, decide?: (answer: 'stop' | 'cancel') => void) => void;
  pause: () => Promise<void>;
}): (purpose: Purpose) => Promise<boolean> {
  let current: Promise<boolean> | undefined;
  let decideNow: ((answer: 'stop' | 'cancel') => void) | undefined;

  async function attempt(purpose: Purpose) {
    // Kept here, because a click can also come while the server is being asked again.
    let decided: 'stop' | 'cancel' | undefined;
    let wake = () => {};
    const decide = (answer: 'stop' | 'cancel') => { decided = answer; waiting(purpose); wake(); };
    const next = async () => {
      if (!decided) {
        decideNow = decide;
        waiting(purpose, decide);
        await Promise.race([new Promise<void>((done) => { wake = done; }), pause()]);
      }
      return decided;
    };
    try {
      return await stopServer({ stop, ask: (running) => ask(purpose, running), next });
    } finally {
      decideNow = undefined;
      waiting(purpose);
    }
  }

  async function run(purpose: Purpose) {
    for (;;) {
      try {
        return await attempt(purpose);
      } catch (failure) {
        if (await ask(purpose, NOTHING, reason(failure)) === 'cancel') return false;
      }
    }
  }

  return async (purpose) => {
    if (current) {
      if (!decideNow) return false;
      decideNow('cancel');
      if (await current || current) return false;
    }
    current = run(purpose).finally(() => { current = undefined; });
    return current;
  };
}

/** Restarts a server of another version than the app, once. Answers what went wrong, if anything. */
export async function matchServer({ version, state, stop, start, reload }: {
  version: string;
  state: () => Promise<{ version: string | null }>;
  stop: () => Promise<boolean>;
  start: () => Promise<unknown>;
  reload: () => void;
}): Promise<string | undefined> {
  const before = await state();
  if (!before.version) return 'The server on this Mac does not run.';
  if (before.version === version || !await stop()) return undefined;
  try {
    await start();
  } catch (failure) {
    return notStarted(failure);
  }
  const after = await state();
  if (after.version !== version) return `The server started again as version ${after.version}, and the app is ${version}. Check your own service file in Library/LaunchAgents.`;
  reload();
  return undefined;
}
