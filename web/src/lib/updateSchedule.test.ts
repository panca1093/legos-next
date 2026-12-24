import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { checkDue } from './updateSchedule.ts';

const MIN = 60_000;
const HOUR = 60 * MIN;

describe('checkDue', () => {
  const rows: [string, number, boolean, boolean, boolean][] = [
    // name, time since the last check, it failed, the app just came to the front, due
    ['just checked', MIN, false, false, false],
    ['open for a few hours', 4 * HOUR, false, false, true],
    ['not yet a few hours', 4 * HOUR - 1, false, false, false],
    ['back after a while', 30 * MIN, false, true, true],
    ['back after a moment', 30 * MIN - 1, false, true, false],
    ['failed, tried again soon', 5 * MIN, true, false, true],
    ['failed just now', 5 * MIN - 1, true, false, false],
    ['failed, back to the front', 5 * MIN, true, true, true],
  ];
  for (const [name, since, failed, focused, due] of rows) {
    it(name, () => {
      const last = 1_000_000;
      assert.equal(checkDue({ now: last + since, last, failed, focused }), due);
    });
  }
});
