import { useState } from 'react';
import { Quote as QuoteIcon } from 'lucide-react';
import { IconButton } from 'virtual:legos-design-system';

/** Quoted words: a chip in the editor, where it can be removed; in a message a few lines that a click opens. */
export function QuoteView({ text, onRemove }: { text: string; onRemove?: () => void }) {
  const [open, setOpen] = useState(false);
  const words = <><QuoteIcon size={12} aria-hidden /><span className="quote-chip-text" title={onRemove && text}>{text}</span></>;
  if (onRemove) return <li className="quote-chip">{words}<IconButton icon="x" label="Remove quote" size="sm" onClick={onRemove} /></li>;
  return <button type="button" data-ds-raw="the quoted words open themselves" className="quote-chip quote-said" aria-expanded={open} onClick={() => setOpen(!open)}>{words}</button>;
}
