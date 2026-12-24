export const CHECK_EVERY = 4 * 60 * 60_000;
export const CHECK_ON_RETURN = 30 * 60_000;
export const RETRY_AFTER = 5 * 60_000;

export function checkDue({ now, last, failed, focused }: { now: number; last: number; failed: boolean; focused: boolean }): boolean {
  return now - last >= (failed ? RETRY_AFTER : focused ? CHECK_ON_RETURN : CHECK_EVERY);
}
