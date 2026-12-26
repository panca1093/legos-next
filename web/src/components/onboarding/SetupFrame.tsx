import type { ReactNode } from 'react';
import { Blocks } from 'lucide-react';
import { IconButton } from 'virtual:legos-design-system';
import type { Pairing } from '../../lib/client';

type Props = {
  dark: boolean;
  onToggleDark: () => void;
  pairing?: Pairing;
  children: ReactNode;
};

export function SetupFrame({ dark, onToggleDark, pairing, children }: Props) {
  return <>
    <header data-tauri-drag-region className="flex items-center gap-2 border-b border-[var(--line)] bg-[var(--surface)] px-6 py-3 [.mac-app:not(.mac-fullscreen)_&]:pl-24">
      <Blocks className="h-5 w-5 text-[var(--accent)]" /><span className="mr-auto text-heading">Legos Studio</span>
      {pairing && <span className="flex items-center gap-2 text-[length:var(--type-body-sm-size)] text-[var(--ink-muted)]"><span className="h-2 w-2 rounded-full bg-[var(--ok)]" />{pairing.kind === 'remote' ? 'Remote server' : 'This Mac'}</span>}
      <IconButton icon={dark ? 'sun' : 'moon'} label="Switch theme" onClick={onToggleDark} />
    </header>
    <main className="setup-field relative isolate flex min-h-0 flex-1 flex-col items-center overflow-y-auto px-4 py-8">
      <div className="animate-msg-rise m-auto flex w-full max-w-sm flex-col items-center gap-4 text-center">{children}</div>
    </main>
  </>;
}
