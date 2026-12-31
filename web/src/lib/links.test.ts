import assert from 'node:assert/strict';
import test from 'node:test';
import { linkIn } from './links.ts';

test('a bare address ends where the sentence goes on', () => {
  const cases: [string, string][] = [
    ['https://docs.google.com/spreadsheets/d/1Pl_F-u9/edit?gid=77#gid=77', 'https://docs.google.com/spreadsheets/d/1Pl_F-u9/edit?gid=77#gid=77'],
    ['https://a.id/x.', 'https://a.id/x'],
    ['https://a.id/x?!', 'https://a.id/x'],
    ['https://a.id/x),', 'https://a.id/x'],
    ['https://a.id/wiki/Go_(game)', 'https://a.id/wiki/Go_(game)'],
    ['https://a.id/wiki/Go_(game)).', 'https://a.id/wiki/Go_(game)'],
    ['http://127.0.0.1:7420/api', 'http://127.0.0.1:7420/api'],
    ['https://a.id/x**', 'https://a.id/x'],
    ['https://a.id/x|', 'https://a.id/x'],
    ['https://', ''],
    ['https://.', ''],
    ['javascript:alert(1)', ''],
    ['ftp://a.id', ''],
  ];
  for (const [written, link] of cases) assert.equal(linkIn(written), link, written);
});
