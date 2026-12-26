import { useEffect, useRef } from 'react';
import { SquareTerminal, Target, Users } from 'lucide-react';
import { Button, Icon } from 'virtual:legos-design-system';
import '../ui/library.css';

export type RunningWork = { turns: number; goals: number; terminals: number };
type Purpose = { kind: 'update'; version: string } | { kind: 'restart' } | { kind: 'quit' };

const words = {
  update: { title: 'Update Legos Studio?', stop: 'Stop and update', wait: 'Update when finished' },
  restart: { title: 'Restart the server?', stop: 'Stop and restart', wait: 'Restart when finished' },
  quit: { title: 'Quit and stop background work?', stop: 'Stop and quit', wait: '' },
};
const count = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;

export function StopServerDialog({ purpose, running, error, onStop, onWait, onClose }: {
  purpose: Purpose;
  running: RunningWork;
  error?: string;
  onStop: () => void;
  onWait: () => void;
  onClose: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => { dialog.current?.showModal(); }, []);
  const text = words[purpose.kind];
  const working = running.turns + running.goals > 0;
  const rows = [
    { n: running.turns, icon: Users, label: count(running.turns, 'agent is working', 'agents are working') },
    { n: running.goals, icon: Target, label: count(running.goals, 'goal is running', 'goals are running') },
    { n: running.terminals, icon: SquareTerminal, label: `${count(running.terminals, 'open terminal', 'open terminals')} will close` },
  ].filter(({ n }) => n > 0);

  return <dialog ref={dialog} className="workspace-dialog studio-workspace-dialog" aria-labelledby="stop-server-title"
    onCancel={(event) => { event.preventDefault(); onClose(); }}>
    <header className="workspace-dialog-header">
      <div className="workspace-dialog-title-row">
        <Icon name="refresh" size={18} />
        <h2 id="stop-server-title" className="title">{text.title}</h2>
      </div>
    </header>
    <div className="workspace-dialog-fields">
      <p className="text-body text-[var(--ink-2)]">
        {purpose.kind === 'update' ? `Version ${purpose.version} restarts the server on this Mac.`
          : purpose.kind === 'restart' ? 'The server on this Mac runs another version than the app.'
            : 'Nothing runs until you open Studio again.'}
      </p>
      <ul className="space-y-2">
        {rows.map(({ icon: RowIcon, label }) => <li key={label} className="flex items-center gap-2 text-body text-[var(--ink)]">
          <RowIcon size={16} aria-hidden /> {label}
        </li>)}
      </ul>
    </div>
    <footer className="workspace-dialog-footer">
      {error ? <p role="alert" className="text-body-sm text-[var(--danger)]">{error}</p> : <span />}
      <div className="flex gap-2">
        <Button variant="ghost" onClick={onClose}>Cancel</Button>
        <Button variant={working ? 'danger' : 'accent'} onClick={onStop}>{text.stop}</Button>
        {working && text.wait && <Button variant="accent" onClick={onWait}>{text.wait}</Button>}
      </div>
    </footer>
  </dialog>;
}
