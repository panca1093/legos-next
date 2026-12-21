import { useEffect, useRef, useState, type ReactNode } from 'react';
import { Check, Copy } from 'lucide-react';
import { highlightedCode } from './CodeEditor';

const inline = (text: string, scope = ''): ReactNode[] => text.split(/(`[^`]+`|\*\*[^*]+\*\*)/).map((part, index) => {
  const key = `${scope}${index}`;
  if (part.length > 2 && part.startsWith('`') && part.endsWith('`')) return <code key={key}>{part.slice(1, -1)}</code>;
  if (part.length > 4 && part.startsWith('**') && part.endsWith('**')) return <strong key={key}>{part.slice(2, -2)}</strong>;
  return part;
});

const cells = (line: string) => line.trim().replace(/^\|/, '').replace(/\|$/, '').split('|').map((cell) => cell.trim());
const isSeparator = (line = '') => line.includes('-') && /^\s*\|?\s*:?-{2,}:?\s*(\|\s*:?-{2,}:?\s*)*\|?\s*$/.test(line);
const bullet = /^\s*(?:[-*]|\d+\.)\s+/;
const heading = /^#{1,6}\s/;

function MdTable({ head, rows }: { head: string[]; rows: string[][] }) {
  const [widths, setWidths] = useState<number[]>();
  const table = useRef<HTMLTableElement>(null);
  function drag(index: number, event: React.PointerEvent) {
    event.preventDefault();
    const start = widths ?? [...(table.current?.querySelectorAll('th') ?? [])].map((th) => th.getBoundingClientRect().width);
    const from = event.clientX;
    const move = (e: PointerEvent) => setWidths(start.map((width, i) => i === index ? Math.max(48, width + e.clientX - from) : width));
    const up = () => { removeEventListener('pointermove', move); removeEventListener('pointerup', up); };
    addEventListener('pointermove', move);
    addEventListener('pointerup', up);
  }
  return <div className="md-table"><table ref={table} style={widths ? { tableLayout: 'fixed', width: widths.reduce((a, b) => a + b, 0) } : undefined}>
    {widths && <colgroup>{widths.map((width, i) => <col key={i} style={{ width }} />)}</colgroup>}
    <thead><tr>{head.map((cell, index) => <th key={index}>{inline(cell)}
      <span className="md-col-resize" role="separator" aria-orientation="vertical" aria-label={`Resize column ${index + 1}`} onPointerDown={(event) => drag(index, event)} onDoubleClick={() => setWidths(undefined)} />
    </th>)}</tr></thead>
    <tbody>{rows.map((row, r) => <tr key={r}>{head.map((_, index) => <td key={index}>{inline(row[index] || '')}</td>)}</tr>)}</tbody>
  </table></div>;
}

function MdCode({ code, lang }: { code: string; lang: string }) {
  const [copied, setCopied] = useState(false);
  const timer = useRef<number | undefined>(undefined);
  useEffect(() => () => window.clearTimeout(timer.current), []);
  async function copy() {
    try {
      await navigator.clipboard.writeText(code);
      setCopied(true);
      window.clearTimeout(timer.current);
      timer.current = window.setTimeout(() => setCopied(false), 1500);
    } catch {
      setCopied(false);
    }
  }
  return <figure className="md-code">
    <figcaption>
      <span>{lang || 'code'}</span>
      <button type="button" className="icon-button md-code-copy" aria-label={copied ? 'Copied code' : 'Copy code'} title={copied ? 'Copied' : 'Copy'}
        onClick={() => void copy()}>
        {copied ? <Check size={13} aria-hidden /> : <Copy size={13} aria-hidden />}
      </button>
    </figcaption>
    <pre><code>{highlightedCode(code, lang)}</code></pre>
  </figure>;
}

export function Markdown({ text, document = false }: { text: string; document?: boolean }) {
  const lines = text.split('\n');
  const startsTable = (index: number) => lines[index].includes('|') && isSeparator(lines[index + 1]);
  const blocks: ReactNode[] = [];
  for (let i = 0; i < lines.length;) {
    const line = lines[i];
    if (line.startsWith('```')) {
      const body: string[] = [];
      const lang = line.slice(3).trim().toLowerCase();
      for (i++; i < lines.length && !lines[i].startsWith('```'); i++) body.push(lines[i]);
      i++;
      blocks.push(<MdCode key={blocks.length} code={body.join('\n')} lang={lang} />);
    } else if (startsTable(i)) {
      const head = cells(line);
      const rows: string[][] = [];
      const piped = line.trim().startsWith('|');
      for (i += 2; i < lines.length && (piped ? lines[i].trim().startsWith('|') : lines[i].includes('|')); i++) rows.push(cells(lines[i]));
      blocks.push(<MdTable key={blocks.length} head={head} rows={rows} />);
    } else if (bullet.test(line)) {
      const ordered = /^\s*\d/.test(line);
      const start = ordered ? parseInt(line.trim(), 10) : undefined;
      const items: string[] = [];
      for (; i < lines.length && bullet.test(lines[i]) && /^\s*\d/.test(lines[i]) === ordered; i++) items.push(lines[i].replace(bullet, ''));
      const list = items.map((item, index) => <li key={index}>{inline(item)}</li>);
      blocks.push(ordered ? <ol start={start} key={blocks.length}>{list}</ol> : <ul key={blocks.length}>{list}</ul>);
    } else if (heading.test(line)) {
      const level = line.match(/^#+/)?.[0].length ?? 1;
      const content = inline(line.replace(/^#+\s+/, ''));
      if (document) {
        const Heading = level === 1 ? 'h3' : level === 2 ? 'h4' : 'h5';
        blocks.push(<Heading className={`md-heading ${level === 1 ? 'text-title' : 'text-heading'}`} key={blocks.length}>{content}</Heading>);
      } else {
        blocks.push(<p className="md-heading" key={blocks.length}>{content}</p>);
      }
      i++;
    } else if (!line.trim()) {
      i++;
    } else {
      const para: string[] = [];
      for (; i < lines.length && lines[i].trim() && !lines[i].startsWith('```') && !bullet.test(lines[i]) && !heading.test(lines[i]) && !startsTable(i); i++) para.push(lines[i]);
      blocks.push(<p key={blocks.length}>{para.flatMap((value, index) => index ? [<br key={`br${index}`} />, ...inline(value, `${index}:`)] : inline(value, '0:'))}</p>);
    }
  }
  return <div className={document ? "markdown markdown-document" : "message-text markdown"}>{blocks}</div>;
}
