import type { Schema } from './client';

export function readUsdLimit(input: string) {
  const value = input.trim();
  if (!value) return null;
  const amount = Number(value);
  if (!/^\d*\.?\d+$/.test(value) || !Number.isFinite(amount)) {
    throw new Error('Enter a non-negative USD amount or leave the field blank.');
  }
  return amount;
}

export function readTokenLimit(input: string) {
  const value = input.trim();
  if (!value) return null;
  const tokens = Number(value);
  if (!/^\d+$/.test(value) || !Number.isSafeInteger(tokens)) {
    throw new Error('Enter a whole number of tokens or leave the field blank.');
  }
  return tokens;
}

export type LimitDraft = { usd: string; tokens: string };

export function limitDraft(settings: Schema['WorkspaceSettings']): LimitDraft {
  return { usd: String(settings.monthly_spend_limit_usd ?? ''), tokens: String(settings.token_budget ?? '') };
}

export function limitChanges(
  draft: LimitDraft, baseline: Schema['WorkspaceSettings'],
): Partial<Pick<Schema['WorkspaceSettings'], 'monthly_spend_limit_usd' | 'token_budget'>> {
  const usd = readUsdLimit(draft.usd);
  const tokens = readTokenLimit(draft.tokens);
  return {
    ...(usd !== (baseline.monthly_spend_limit_usd == null ? null : Number(baseline.monthly_spend_limit_usd))
      && { monthly_spend_limit_usd: usd }),
    ...(tokens !== (baseline.token_budget ?? null) && { token_budget: tokens }),
  };
}
