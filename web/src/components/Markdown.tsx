import { useEffect, useRef, useState, type ReactNode } from 'react';
import { Check, Copy } from 'lucide-react';
import { highlightedCode } from './CodeEditor';

const TOKEN = /(``.+?``|`[^`]+`|\*\*.+?\*\*|(?<!\w)__.+?__(?!\w)|~~.+?~~|\[[^\]]+\]\((?:https?:\/\/|mailto:)[^)\s]+\)|\*[^*\s](?:[^*]*[^*\s])?\*|(?<!\w)_[^_\s](?:[^_]*[^_\s])?_(?!\w))/;

const inline = (text: string, scope = ''): ReactNode[] => text.split(TOKEN).map((part, index) => {
  if (index % 2 === 0) return part;
  const key = `${scope}${index}`;
  const deeper = `${key}:`;
  if (part.startsWith('``')) return <code key={key}>{part.slice(2, -2)}</code>;
  if (part.startsWith('`')) return <code key={key}>{part.slice(1, -1)}</code>;
  if (part.startsWith('**')) return <strong key={key}>{inline(part.slice(2, -2), deeper)}</strong>;
  if (part.startsWith('__')) return <strong key={key}>{inline(part.slice(2, -2), deeper)}</strong>;
  if (part.startsWith('~~')) return <del key={key}>{inline(part.slice(2, -2), deeper)}</del>;
  if (part.startsWith('[')) {
    const split = part.lastIndexOf('](');
    return <a key={key} href={part.slice(split + 2, -1)} target="_blank" rel="noreferrer">{inline(part.slice(1, split), deeper)}</a>;
  }
  return <em key={key}>{inline(part.slice(1, -1), deeper)}</em>;
});

const cells = (line: string) => line.trim().replace(/^\|/, '').replace(/\|$/, '').split('|').map((cell) => cell.trim());
const isSeparator = (line = '') => line.includes('-') && /^\s*\|?\s*:?-{2,}:?\s*(\|\s*:?-{2,}:?\s*)*\|?\s*$/.test(line);
const bullet = /^(\s*)(?:([-*+])|(\d+)[.)])\s+/;
const rule = /^\s*([-*_])(?:\s*\1){2,}\s*$/;
const fence = /^(\s*)(```|~~~)(.*)$/;
const quote = /^\s*>/;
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

const indentOf = (line: string) => line.length - line.trimStart().length;

function blocksOf(lines: string[], document: boolean, tight = false): ReactNode[] {
  const startsTable = (index: number) => lines[index].includes('|') && isSeparator(lines[index + 1]);
  const blocks: ReactNode[] = [];
  for (let i = 0; i < lines.length;) {
    const line = lines[i];
    const open = fence.exec(line);
    if (open) {
      const body: string[] = [];
      const lang = open[3].trim().toLowerCase();
      for (i++; i < lines.length && !lines[i].trimStart().startsWith(open[2]); i++) body.push(lines[i].slice(Math.min(open[1].length, indentOf(lines[i]))));
      i++;
      blocks.push(<MdCode key={blocks.length} code={body.join('\n')} lang={lang} />);
    } else if (rule.test(line)) {
      blocks.push(<hr key={blocks.length} />);
      i++;
    } else if (startsTable(i)) {
      const head = cells(line);
      const rows: string[][] = [];
      const piped = line.trim().startsWith('|');
      for (i += 2; i < lines.length && (piped ? lines[i].trim().startsWith('|') : lines[i].includes('|')); i++) rows.push(cells(lines[i]));
      blocks.push(<MdTable key={blocks.length} head={head} rows={rows} />);
    } else if (bullet.test(line)) {
      const base = indentOf(line);
      const ordered = !!bullet.exec(line)![3];
      const start = ordered ? parseInt(line.trim(), 10) : undefined;
      const items: ReactNode[] = [];
      while (i < lines.length) {
        const head = bullet.exec(lines[i]);
        if (!head || indentOf(lines[i]) !== base || !!head[3] !== ordered || rule.test(lines[i])) break;
        const content = [lines[i].slice(head[0].length)];
        const inner = head[0].length;
        for (i++; i < lines.length; i++) {
          const next = lines[i];
          if (!next.trim()) {
            const after = lines.slice(i + 1).find((value) => value.trim());
            if (after === undefined || indentOf(after) <= base) break;
            content.push('');
          } else if (indentOf(next) > base) {
            content.push(next.slice(Math.min(inner, indentOf(next))));
          } else break;
        }
        items.push(<li key={items.length}>{blocksOf(content, document, true)}</li>);
      }
      blocks.push(ordered ? <ol start={start} key={blocks.length}>{items}</ol> : <ul key={blocks.length}>{items}</ul>);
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
    } else if (quote.test(line)) {
      const body: string[] = [];
      for (; i < lines.length && quote.test(lines[i]); i++) body.push(lines[i].replace(/^\s*> ?/, ''));
      blocks.push(<blockquote key={blocks.length}>{blocksOf(body, document)}</blockquote>);
    } else {
      const para: string[] = [];
      for (; i < lines.length && lines[i].trim() && !fence.test(lines[i]) && !bullet.test(lines[i]) && !heading.test(lines[i]) && !quote.test(lines[i]) && !rule.test(lines[i]) && !startsTable(i); i++) para.push(lines[i]);
      const content = para.flatMap((value, index) => index ? [<br key={`br${index}`} />, ...inline(value, `${index}:`)] : inline(value, '0:'));
      blocks.push(tight ? <span key={blocks.length}>{content}</span> : <p key={blocks.length}>{content}</p>);
    }
  }
  return blocks;
}

export function Markdown({ text, document = false }: { text: string; document?: boolean }) {
  const blocks = blocksOf(text.replace(/^\t+/gm, (tabs) => '  '.repeat(tabs.length)).split('\n'), document);
  return <div className={document ? "markdown markdown-document" : "message-text markdown"}>{blocks}</div>;
}
