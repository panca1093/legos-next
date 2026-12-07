import { FileText, Globe, GitBranch, Scale, Table2, Zap } from 'lucide-react';
import type { GoalType } from '../types/studio';
import { TYPE_NAME } from '../hooks/useGoalChats';

const ICONS = {
  code: GitBranch,
  doc: FileText,
  research: Globe,
  decision: Scale,
  ops: Zap,
  data: Table2,
} as const;

/** The type of a goal as a small icon. Types never get their own colour; the name is in the tooltip. */
export function GoalTypeIcon({ type, className = 'h-3.5 w-3.5' }: { type: GoalType; className?: string }) {
  const Icon = ICONS[type];
  return <Icon className={className} aria-label={TYPE_NAME[type]} role="img" />;
}
