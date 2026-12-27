import assert from 'node:assert/strict';
import { describe as group, it } from 'node:test';
import { describe, openFor, resumeIn, type OpenTerminal } from './terminals.ts';

const at = (minute: number) => new Date(Date.UTC(2026, 11, 27, 10, minute)).toISOString();
const terminal = (id: string, more: Partial<OpenTerminal> = {}): OpenTerminal => ({
  id, space_id: 's', cwd: '/home/a/payments', shell: '/bin/zsh', title: 'zsh', cols: 80, rows: 24, state: 'running', created_at: at(0), ...more,
});

group('resumeIn', () => {
  const items = [
    terminal('old', { worktree_id: 'w', created_at: at(1) }), terminal('last', { worktree_id: 'w', created_at: at(3) }),
    terminal('ended', { worktree_id: 'w', created_at: at(5), state: 'exited' }), terminal('source', { source_id: 'r', created_at: at(2) }),
  ];
  for (const [name, folder, want] of [
    ['the last one that runs there', 'w', 'last'], ['a repository folder', 'r', 'source'],
    ['nothing runs there', 'x', undefined], ['no folder is known', undefined, undefined],
  ] as const) it(name, () => assert.equal(resumeIn(items, folder)?.id, want));
});

group('openFor', () => {
  for (const [minutes, want] of [[0, 'now'], [1, '1 min'], [59, '59 min'], [60, '1 h'], [1439, '23 h'], [1440, '1 d']] as const) {
    it(want, () => assert.equal(openFor(at(0), Date.parse(at(0)) + minutes * 60_000), want));
  }
});

group('describe', () => {
  const places = [{ id: 'w', label: 'payments · main' }];
  const devices = [{ id: 'mac', name: 'Legos Studio on Mac' }, { id: 'phone', name: 'iPhone' }];
  const say = (more: Partial<OpenTerminal>) => describe(terminal('t', more), places, devices, 'mac', Date.parse(at(2)));
  it('names the command, the place and the time', () => assert.deepEqual(say({ command: 'npm run dev', worktree_id: 'w', device_id: 'mac' }),
    { name: 'npm run dev', busy: true, place: 'payments · main', from: undefined, since: '2 min' }));
  it('names the shell when nothing runs, and the folder when the place is gone', () => assert.deepEqual(say({ worktree_id: 'gone' }),
    { name: 'zsh', busy: false, place: 'payments', from: undefined, since: '2 min' }));
  it('names another device', () => assert.equal(say({ device_id: 'phone' }).from, 'iPhone'));
});
