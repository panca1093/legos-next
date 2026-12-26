import type { Schema } from './client';

type Session = Pick<Schema['SessionSummary'], 'id' | 'effort' | 'model' | 'updated_at'>;
type Lead = Pick<Schema['Agent'], 'id' | 'engine_id'>;

/** The level picked in this session, if the same agent still runs on the same engine. */
export function sessionEffort(session?: Session, lead?: Lead): string | undefined {
  const fits = (choice?: { agent_id: string; engine_id: string }) => choice?.agent_id === lead?.id && choice?.engine_id === lead?.engine_id;
  if (!lead) return undefined;
  if (session?.effort && fits(session.effort)) return session.effort.id;
  return session?.model && fits(session.model) ? session.model.effort_id : undefined;
}

/** The level of the newest session of this agent that has one, unless the engine `refused` that choice before. */
export function lastEffort(sessions: Session[], lead?: Lead, refused?: string | null): { level: string; choice: string } | undefined {
  const newest = [...sessions].sort((a, b) => (b.updated_at || '').localeCompare(a.updated_at || ''));
  const found = newest.find((session) => sessionEffort(session, lead));
  const level = sessionEffort(found, lead);
  const choice = `${found?.id}:${level}`;
  return level && choice !== refused ? { level, choice } : undefined;
}
