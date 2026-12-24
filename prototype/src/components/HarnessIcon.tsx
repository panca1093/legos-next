import antigravity from '@lobehub/icons-static-svg/icons/antigravity-color.svg?inline';
import claude from '@lobehub/icons-static-svg/icons/claude-color.svg';
import codex from '@lobehub/icons-static-svg/icons/codex-color.svg';
import gemini from '@lobehub/icons-static-svg/icons/gemini-color.svg';
import { SquareTerminal } from 'lucide-react';
import type { EngineId } from '../types/studio';

const icons: Partial<Record<EngineId, string>> = { antigravity, claude, codex, gemini };

export function HarnessIcon({ id }: { id: EngineId }) {
  return icons[id] ? <img alt="" src={icons[id]} className="h-3.5 w-3.5 shrink-0" /> : <SquareTerminal size={14} aria-hidden className="shrink-0" />;
}
