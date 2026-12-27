import { useState } from 'react';
import { Plus, Square, SquareTerminal } from 'lucide-react';
import { Button } from 'virtual:legos-design-system';

export type OpenTerminal = {
  id: string;
  /** What runs in it now, or the shell when nothing does. */
  command: string;
  busy: boolean;
  /** Repository and branch, or the folder. */
  place: string;
  since: string;
  /** Another device that opened it. */
  from?: string;
  shown: boolean;
};

/** The open terminals of this node, beside the panes. Choosing one shows it; ending one stops its shell. */
export function TerminalList({ items, focused, onOpen, onEnd, onNew }: {
  items: OpenTerminal[]; focused?: string;
  onOpen: (id: string) => void; onEnd: (id: string) => void; onNew: () => void;
}) {
  const [ending, setEnding] = useState<string>();
  return <nav className="terminal-list" aria-label="Open terminals">
    <header>
      <h2>Terminals</h2>
      <button type="button" className="icon-button" title="New terminal" aria-label="New terminal" onClick={onNew}><Plus size={14} aria-hidden /></button>
    </header>
    <ul>
      {items.map((item) => <li key={item.id} data-current={item.id === focused || undefined}>
        {ending === item.id ? <div className="terminal-list-ask">
          <p>End <strong>{item.command}</strong>? It is still running.</p>
          <div>
            <Button variant="danger" size="sm" onClick={() => { setEnding(undefined); onEnd(item.id); }}>End</Button>
            <Button variant="ghost" size="sm" onClick={() => setEnding(undefined)}>Keep</Button>
          </div>
        </div> : <>
          <button type="button" className="terminal-list-row" aria-current={item.id === focused || undefined} onClick={() => onOpen(item.id)}>
            <SquareTerminal size={14} aria-hidden data-busy={item.busy || undefined} />
            <span>
              <strong>{item.command}</strong>
              <small>{item.place}{item.from ? ` · from ${item.from}` : ''}</small>
            </span>
            <time>{item.since}</time>
          </button>
          <button type="button" className="icon-button terminal-list-end" title="End terminal" aria-label={`End ${item.command} in ${item.place}`}
            onClick={() => { if (item.busy) setEnding(item.id); else onEnd(item.id); }}><Square size={12} aria-hidden /></button>
        </>}
      </li>)}
    </ul>
  </nav>;
}
