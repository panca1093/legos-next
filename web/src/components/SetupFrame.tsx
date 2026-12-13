import type { ReactNode } from 'react';
import { Blocks } from 'lucide-react';
import { IconButton } from 'virtual:legos-design-system';
import type { Pairing } from '../lib/client';

type Props = {
  dark: boolean;
  onToggleDark: () => void;
  pairing?: Pairing;
  portrait: ReactNode;
  children: ReactNode;
};

export function SetupFrame({ dark, onToggleDark, pairing, portrait, children }: Props) {
  return <main className="flex min-h-0 flex-1 flex-col overflow-y-auto">
    <header data-tauri-drag-region className="flex items-center gap-2 px-6 py-4 [.mac-app_&]:pl-24">
      <Blocks className="h-5 w-5 text-[var(--accent)]" /><span className="mr-auto text-heading">Legos Studio</span>
      {pairing && <span className="flex items-center gap-2 text-[length:var(--type-body-sm-size)] text-[var(--ink-muted)]"><span className="h-2 w-2 rounded-full bg-[var(--ok)]" />{pairing.kind === 'remote' ? 'Remote server' : 'This Mac'}</span>}
      <IconButton icon={dark ? 'sun' : 'moon'} label="Switch theme" onClick={onToggleDark} />
    </header>
    <div className="m-auto w-full max-w-5xl px-4 pb-12">
      <div className="grid overflow-hidden md:min-h-[min(39rem,80vh)] rounded-ds-lg border border-[var(--border-subtle)] bg-[var(--surface)] shadow-[var(--shadow-frame)] md:grid-cols-[40%_1fr]">
        <section className="relative isolate flex flex-col items-center justify-center gap-5 overflow-hidden bg-[var(--deep)] px-4 py-4 md:py-8 text-[var(--on-deep)]">
          <div aria-hidden className="pointer-events-none absolute -z-10 h-64 w-64 rounded-full border border-current opacity-10">
            <div className="absolute -inset-12 rounded-full border border-current" />
            <div className="absolute -inset-24 rounded-full border border-current" />
          </div>
          {portrait}
        </section>
        <section className="flex min-w-0 flex-col justify-center gap-5 p-5 lg:p-12">
          {children}
        </section>
      </div>
    </div>
  </main>;
}
