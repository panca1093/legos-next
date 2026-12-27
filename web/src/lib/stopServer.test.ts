import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { stopServer, type Answer, type RunningWork } from './stopServer.ts';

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
