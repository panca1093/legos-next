import type { Schema } from './client';

type Session = Pick<Schema['SessionSummary'], 'effort' | 'model' | 'updated_at'>;
type Lead = Pick<Schema['Agent'], 'id' | 'engine_id'>;

/** The level picked in this session, if the same agent still runs on the same engine. */
export function sessionEffort(session?: Session, lead?: Lead): string | undefined {
  const fits = (choice?: { agent_id: string; engine_id: string }) => choice?.agent_id === lead?.id && choice?.engine_id === lead?.engine_id;
  if (!lead) return undefined;
  if (session?.effort && fits(session.effort)) return session.effort.id;
  return session?.model && fits(session.model) ? session.model.effort_id : undefined;
}

/** The level of the newest session of this agent that has one. */
export function lastEffort(sessions: Session[], lead?: Lead): string | undefined {
  const newest = [...sessions].sort((a, b) => (b.updated_at || '').localeCompare(a.updated_at || ''));
  return newest.map((session) => sessionEffort(session, lead)).find(Boolean);
}
