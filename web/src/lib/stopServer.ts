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
  if (!running) return true;
  let answer: Answer | undefined = await ask(running);
  while (answer !== 'cancel') {
    const now = answer === 'stop';
    running = await stop(now, true);
    if (!running) return true;
    answer = await next();
  }
  return false;
}
