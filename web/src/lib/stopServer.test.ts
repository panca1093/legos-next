import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { matchServer, serverStopper, type Answer, type RunningWork } from './stopServer.ts';

type Step = { ask: Answer; meanwhile?: string } | { card: 'stop' | 'cancel'; meanwhile?: string } | { poll: true; meanwhile?: string };

/**
 * A server with work, named t1, g1 or x1 for a turn, a goal or a terminal, and an owner who follows `steps`.
 * `meanwhile` is what runs instead from that moment, before the answer arrives.
 */
function studio(work: string, steps: Step[], failAt?: number) {
  let running = work.split(' ').filter(Boolean);
  let calls = 0;
  let decide: ((answer: 'stop' | 'cancel') => void) | undefined;
  const log = { questions: [] as string[], shown: new Set<string>(), ended: undefined as string[] | undefined, purposes: new Set<string>() };
  const change = (step?: Step) => { if (step?.meanwhile !== undefined) running = step.meanwhile.split(' ').filter(Boolean); };
  const count = (kind: string) => running.filter((id) => id.startsWith(kind)).length;
  const run = serverStopper<string>({
    stop: async (purpose, mayEnd, endTerminals) => {
      log.purposes.add(purpose);
      calls += 1;
      if (calls === failAt) throw new Error('no answer');
      if (running.every((id) => mayEnd.includes(id) || (endTerminals && id.startsWith('x')))) { log.ended = running; return null; }
      return { turns: count('t'), goals: count('g'), terminals: count('x'), ids: [...running] };
    },
    ask: async (purpose, now, error) => {
      log.questions.push(`${purpose}: ${error ?? now.ids.join(' ')}`);
      now.ids.forEach((id) => log.shown.add(id));
      const step = steps.shift();
      change(step);
      return step && 'ask' in step ? step.ask : 'cancel';
    },
    waiting: (_, now) => { decide = now; },
    pause: async () => {
      await new Promise((done) => setTimeout(done));
      const step = steps[0];
      if (!step) return new Promise(() => {});
      steps.shift();
      change(step);
      if ('card' in step) decide?.(step.card);
    },
  });
  const waits = async () => { while (!decide) await new Promise((done) => setTimeout(done)); };
  return { run, log, waits };
}

describe('serverStopper', () => {
  const rows: [string, string, Step[], boolean, string[], string[] | undefined][] = [
    // name, what runs, what the owner does, stopped, questions, what ended
    ['stops an idle server without a question', '', [], true, [], []],
    ['changes nothing after cancel', 't1', [{ ask: 'cancel' }], false, ['update: t1'], undefined],
    ['ends the work it showed', 't1 g1 x1', [{ ask: 'stop' }], true, ['update: t1 g1 x1'], ['t1', 'g1', 'x1']],
    ['asks again about a turn that started since', 'x1', [{ ask: 'stop', meanwhile: 'x1 t1' }, { ask: 'cancel' }], false, ['update: x1', 'update: x1 t1'], undefined],
    ['asks again about a second turn', 't1', [{ ask: 'stop', meanwhile: 't1 t2' }, { ask: 'stop' }], true, ['update: t1', 'update: t1 t2'], ['t1', 't2']],
    ['asks again about a goal', 't1', [{ ask: 'stop', meanwhile: 't1 g1' }, { ask: 'cancel' }], false, ['update: t1', 'update: t1 g1'], undefined],
    ['asks again when another turn took the place', 't1', [{ ask: 'stop', meanwhile: 't2' }, { ask: 'cancel' }], false, ['update: t1', 'update: t2'], undefined],
    ['asks again about a terminal', 't1', [{ ask: 'stop', meanwhile: 't1 x1' }, { ask: 'stop' }], true, ['update: t1', 'update: t1 x1'], ['t1', 'x1']],
    ['waits for the work, but not for terminals', 't1 x1', [{ ask: 'wait' }, { poll: true }, { poll: true, meanwhile: 'x1 x2' }], true, ['update: t1 x1'], ['x1', 'x2']],
    ['cancels while waiting', 't1', [{ ask: 'wait' }, { card: 'cancel' }], false, ['update: t1'], undefined],
    ['shows what runs by now before the card stops it', 't1', [{ ask: 'wait' }, { card: 'stop', meanwhile: 'g1' }, { ask: 'stop' }], true, ['update: t1', 'update: g1'], ['g1']],
    ['waits again after the card asked', 't1', [{ ask: 'wait' }, { card: 'stop' }, { ask: 'wait' }, { poll: true, meanwhile: '' }], true, ['update: t1', 'update: t1'], []],
  ];
  for (const [name, work, steps, stopped, questions, ended] of rows) {
    it(name, async () => {
      const { run, log } = studio(work, [...steps]);
      assert.equal(await run('update'), stopped);
      assert.deepEqual([log.questions, log.ended], [questions, ended]);
      const unseen = (log.ended ?? []).filter((id) => !log.shown.has(id) && !id.startsWith('x'));
      assert.deepEqual(unseen, [], 'ended without being shown');
    });
  }
  it('forgets an earlier "stop" after a failure', async () => {
    const { run, log } = studio('t1', [{ ask: 'stop' }, { ask: 'stop' }, { ask: 'wait' }, { card: 'cancel' }], 2);
    assert.equal(await run('update'), false);
    assert.deepEqual([log.questions, log.ended], [['update: t1', 'update: no answer', 'update: t1'], undefined]);
  });
  it('lets one quit take over from an update that waits, also when two come', async () => {
    const { run, log, waits } = studio('t1', [{ ask: 'wait' }]);
    const update = run('update');
    await waits();
    assert.deepEqual(await Promise.all([run('quit'), run('quit'), update]), [false, false, false]);
    assert.deepEqual(log.questions, ['update: t1', 'quit: t1']);
    assert.deepEqual([...log.purposes], ['update', 'quit']);
  });
  it('asks one question at a time', async () => {
    const { run, log } = studio('t1', [{ ask: 'cancel' }]);
    assert.deepEqual(await Promise.all([run('update'), run('quit')]), [false, false]);
    assert.deepEqual(log.questions, ['update: t1']);
  });
});

describe('matchServer', () => {
  const versions = (...list: (string | null)[]) => async () => ({ version: list.length > 1 ? list.shift()! : list[0] });
  const match = async (state: () => Promise<{ version: string | null }>, start = async () => {}) => {
    const steps: string[] = [];
    const said = await matchServer({
      version: '2', state, stop: async () => { steps.push('stop'); return true; },
      start: async () => { steps.push('start'); await start(); }, reload: () => { steps.push('reload'); },
    });
    return { steps, said };
  };
  it('leaves a server of the same version alone', async () => {
    assert.deepEqual(await match(versions('2')), { steps: [], said: undefined });
  });
  it('restarts an older one and loads again', async () => {
    assert.deepEqual(await match(versions('1', '2')), { steps: ['stop', 'start', 'reload'], said: undefined });
  });
  it('does not load again when the same old one comes back', async () => {
    const { steps, said } = await match(versions('1'));
    assert.deepEqual(steps, ['stop', 'start']);
    assert.match(said ?? '', /version 1/);
  });
  it('says why the server did not start', async () => {
    const { steps, said } = await match(versions('1'), async () => { throw 'port is taken'; });
    assert.deepEqual([steps, said], [['stop', 'start'], 'The server does not start: port is taken']);
  });
  it('says so when no server runs', async () => {
    const { steps, said } = await match(versions(null));
    assert.deepEqual(steps, []);
    assert.match(said ?? '', /does not run/);
  });
});
