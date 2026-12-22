import assert from 'node:assert/strict';
import { it } from 'node:test';
import { limitChanges, limitDraft } from './budgetLimits.ts';

it('renders null and zero distinctly and sends only changed limits', () => {
  const initial = { monthly_spend_limit_usd: null, token_budget: null };
  assert.deepEqual(limitDraft(initial), { usd: '', tokens: '' });
  assert.deepEqual(limitChanges({ usd: '', tokens: '' }, initial), {});
  assert.deepEqual(limitChanges({ usd: '0', tokens: '' }, initial), { monthly_spend_limit_usd: 0 });
  assert.deepEqual(limitChanges({ usd: '', tokens: '0' }, initial), { token_budget: 0 });
  assert.deepEqual(limitDraft({ monthly_spend_limit_usd: 0, token_budget: 0 }), { usd: '0', tokens: '0' });
  assert.deepEqual(
    limitChanges({ usd: '', tokens: '0' }, { monthly_spend_limit_usd: 0, token_budget: 0 }),
    { monthly_spend_limit_usd: null },
  );
  assert.deepEqual(limitChanges({ usd: '13.5', tokens: '' }, { monthly_spend_limit_usd: '13.50', token_budget: 5 }),
    { token_budget: null });
});

it('rejects invalid drafts rather than converting them to zero or null', () => {
  for (const usd of ['-1', '1e2', 'abc']) {
    assert.throws(() => limitChanges({ usd, tokens: '' }, {}), /non-negative USD amount/);
  }
  for (const tokens of ['-1', '1.5', '9007199254740992']) {
    assert.throws(() => limitChanges({ usd: '', tokens }, {}), /whole number of tokens/);
  }
});
