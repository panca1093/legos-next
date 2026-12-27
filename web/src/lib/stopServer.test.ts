import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { matchServer, serverStopper, stopServer, type Answer, type RunningWork } from './stopServer.ts';

const busy: RunningWork = { turns: 1, goals: 0, terminals: 2 };

/** Plays the server and the owner, and writes down what the server was asked. */
function play(replies: (RunningWork | null)[], answer: Answer, later: (Exclude<Answer, 'wait'> | undefined)[] = []) {
  const asked: string[] = [];
  let questions = 0;
  const stopped = stopServer({
    stop: async (work, terminals) => { asked.push(`${work ? 'work' : ''}/${terminals ? 'terminals' : ''}`); return replies.shift() ?? null; },
    ask: async () => { questions += 1; return answer; },
    next: async () => later.shift(),
  });
  return stopped.then((done) => ({ done, asked, questions }));
}

describe('stopServer', () => {
  it('stops an idle server without a question', async () => {
    assert.deepEqual(await play([null], 'cancel'), { done: true, asked: ['/'], questions: 0 });
  });
  it('ends work only when the owner says so', async () => {
    assert.deepEqual(await play([busy, null], 'stop'), { done: true, asked: ['/', 'work/terminals'], questions: 1 });
  });
  it('changes nothing after cancel', async () => {
    assert.deepEqual(await play([busy], 'cancel'), { done: false, asked: ['/'], questions: 1 });
  });
  it('waits for the work, but not for terminals', async () => {
    assert.deepEqual(await play([busy, busy, busy, null], 'wait'), { done: true, asked: ['/', '/terminals', '/terminals', '/terminals'], questions: 1 });
  });
  it('lets the owner stop or cancel while waiting', async () => {
    assert.deepEqual(await play([busy, busy, null], 'wait', ['stop']), { done: true, asked: ['/', '/terminals', 'work/terminals'], questions: 1 });
    assert.deepEqual(await play([busy, busy], 'wait', ['cancel']), { done: false, asked: ['/', '/terminals'], questions: 1 });
  });
});

/** The owner in front of the app: `answers` are given to the questions, one after the other. */
function studio(replies: (RunningWork | null | Error)[], answers: Answer[]) {
  const asked: string[] = [];
  const questions: string[] = [];
  let decide: ((answer: 'stop' | 'cancel') => void) | undefined;
  const run = serverStopper<string>({
    stop: async (work, terminals) => {
      asked.push(`${work ? 'work' : ''}/${terminals ? 'terminals' : ''}`);
      const reply = replies.shift() ?? null;
      if (reply instanceof Error) throw reply;
      return reply;
    },
    ask: async (purpose, _, error) => { questions.push(error ? `${purpose}: ${error}` : purpose); return answers.shift() ?? 'cancel'; },
    waiting: (_, now) => { decide = now; },
    pause: () => new Promise(() => {}),
  });
  const shown = async () => { while (!decide) await new Promise((done) => setTimeout(done)); return decide; };
  return { run, asked, questions, shown };
}

describe('what the owner did not see', () => {
  const terminal: RunningWork = { turns: 0, goals: 0, terminals: 1 };
  it('asks again when a turn started while the question was open', async () => {
    const { run, asked, questions } = studio([terminal, busy], ['stop', 'cancel']);
    assert.equal(await run('update'), false);
    assert.deepEqual([asked, questions], [['/', '/terminals'], ['update', 'update']]);
  });
  it('asks again when a terminal opened while the question was open', async () => {
    const { run, asked } = studio([{ turns: 1, goals: 0, terminals: 0 }, busy, null], ['stop', 'stop']);
    assert.equal(await run('update'), true);
    assert.deepEqual(asked, ['/', 'work/', 'work/terminals']);
  });
});

describe('serverStopper', () => {
  it('runs one quit when two come while an update is asked again', async () => {
    const { run, questions, shown } = studio([busy, busy, busy], ['wait', 'cancel']);
    const update = run('update');
    await shown();
    assert.deepEqual(await Promise.all([run('quit'), run('quit'), update]), [false, false, false]);
    assert.deepEqual(questions, ['update', 'quit']);
  });
  it('forgets an earlier "stop" after a failure: waiting again ends no work', async () => {
    const { run, asked, shown } = studio([busy, busy, new Error('no answer'), busy, busy], ['wait', 'stop', 'wait']);
    const done = run('update');
    (await shown())('stop');
    await new Promise((later) => setTimeout(later, 5));
    (await shown())('cancel');
    assert.equal(await done, false);
    assert.deepEqual(asked, ['/', '/terminals', 'work/terminals', '/', '/terminals']);
  });
  it('lets a quit take over from an update that waits', async () => {
    const { run, questions, shown } = studio([busy, busy, busy, null], ['wait', 'stop']);
    const update = run('update');
    await shown();
    assert.equal(await run('quit'), true);
    assert.equal(await update, false);
    assert.deepEqual(questions, ['update', 'quit']);
  });
  it('asks one question at a time', async () => {
    const { run, questions } = studio([busy, busy], ['cancel']);
    const [first, second] = await Promise.all([run('update'), run('quit')]);
    assert.deepEqual([first, second, questions], [false, false, ['update']]);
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
