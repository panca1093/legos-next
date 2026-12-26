import { FileText, Globe, GitBranch, Scale, Table2, Zap } from 'lucide-react';
import { TYPE_NAME, type GoalType } from '../../lib/goals';

const ICONS = { code: GitBranch, doc: FileText, research: Globe, decision: Scale, ops: Zap, data: Table2 } as const;

/** The type of a goal as a small icon. Types never get their own colour; the name is in the tooltip. */
export function GoalTypeIcon({ type, size = 14 }: { type: GoalType; size?: number }) {
  const Icon = ICONS[type];
  return <Icon size={size} aria-label={TYPE_NAME[type]} role="img" />;
}
