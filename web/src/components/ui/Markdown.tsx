import { createContext, Fragment, useContext, useEffect, useRef, useState, type ReactNode } from 'react';
import { Check, Copy, WrapText } from 'lucide-react';
import { parseFileLink, type FileLink } from '../../lib/fileLinks';
import { linkIn } from '../../lib/links';
import { highlightedCode } from '../work/CodeEditor';

/** Gives the action that opens a file, or nothing when it is outside the open workspace. */
export const FileOpener = createContext<(file: FileLink) => (() => void) | undefined>(() => undefined);

function MdFile({ file, raw, children }: { file: FileLink; raw?: string; children: ReactNode }) {
  const open = useContext(FileOpener)(file);
  if (!open) return raw ?? <span title={file.path}>{children}</span>;
  // A <button> is laid out as a block inside text, so a long name would break the sentence.
  return <a role="button" tabIndex={0} className="md-file" title={file.path} onClick={open}
    onKeyDown={(event) => { if (event.key === 'Enter' || event.key === ' ') { event.preventDefault(); open(); } }}>{children}</a>;
}

const TOKEN = /(```.+?```|``.+?``|`[^`]+`|\*\*.+?\*\*|__.+?__|~~.+?~~|\[[^\][]{1,200}\]\((?:https?:\/\/|mailto:|file:\/\/\/|\/(?!\/))(?:[^()\s]|\([^()\s]*\))+\)|<https?:\/\/[^\s<>]+>|https?:\/\/[^\s<>"'`|]+|\*[^*\s](?:[^*]*[^*\s])?\*|_[^_\s](?:[^_]*[^_\s])?_)/;

const inline = (text: string, scope = '', linked = false): ReactNode[] => text.split(TOKEN).map((part, index, parts) => {
  if (index % 2 === 0) return part;
  if (/^<?https?:/i.test(part)) {
    const written = part.startsWith('<') ? part.slice(1, -1) : part;
    const href = linkIn(written);
    if (!href || linked) return part;
    return <Fragment key={`${scope}${index}`}><a href={href} target="_blank" rel="noreferrer">{href}</a>{inline(written.slice(href.length), `${scope}${index}:`)}</Fragment>;
  }
  const loose = !part.startsWith('**') && !part.startsWith('`') && !part.startsWith('~~') && !part.startsWith('[');
  const inner = part.slice(part.startsWith('__') ? 2 : 1, part.startsWith('__') ? -2 : -1);
  if (loose && (/[\w/]/.test(parts[index - 1].slice(-1)) || /[\w/]/.test(parts[index + 1].charAt(0)) || /^[./]/.test(inner))) return part;
  const key = `${scope}${index}`;
  const deeper = `${key}:`;
  if (part.startsWith('```')) return <code key={key}>{part.slice(3, -3)}</code>;
  if (part.startsWith('``')) return <code key={key}>{part.slice(2, -2)}</code>;
  if (part.startsWith('`')) return <code key={key}>{part.slice(1, -1)}</code>;
  if (part.startsWith('**')) return <strong key={key}>{inline(part.slice(2, -2), deeper, linked)}</strong>;
  if (part.startsWith('__')) return <strong key={key}>{inline(part.slice(2, -2), deeper, linked)}</strong>;
  if (part.startsWith('~~')) return <del key={key}>{inline(part.slice(2, -2), deeper, linked)}</del>;
  if (part.startsWith('[')) {
    const split = part.lastIndexOf('](');
    const href = part.slice(split + 2, -1);
    const label = part.slice(1, split);
    if (/^(?:file:|\/)/.test(href)) {
      const file = parseFileLink(href);
      if (!file) return part;
      const name = parseFileLink(label)?.path === file.path ? file.path.split('/').at(-1) + file.range : undefined;
      // Outside the workspace a bare /path may be a route or code, so it stays as written.
      return <MdFile key={key} file={file} raw={href.startsWith('/') && !file.range ? part : undefined}>
        {name ?? <>{inline(label, deeper)}{/(?::|#L)\d/.test(label) ? '' : file.range}</>}
      </MdFile>;
    }
    return <a key={key} href={href} target="_blank" rel="noreferrer">{inline(label, deeper, true)}</a>;
  }
  return <em key={key}>{inline(part.slice(1, -1), deeper, linked)}</em>;
});

const cells = (line: string) => line.trim().replace(/^\|/, '').replace(/\|$/, '').split('|').map((cell) => cell.trim());
const isSeparator = (line = '') => line.includes('-') && /^\s*\|?\s*:?-{2,}:?\s*(\|\s*:?-{2,}:?\s*)*\|?\s*$/.test(line);
const bullet = /^(\s*)(?:([-*+])|(\d+)[.)])\s+/;
const rule = /^\s*([-*_])(?:\s*\1){2,}\s*$/;
const fence = /^(\s*)(```|~~~)([^`]*)$/;
const quote = /^\s*>(?: |$)/;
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
  const [wrap, setWrap] = useState(true);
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
      <button type="button" className="icon-button md-code-copy md-code-wrap" aria-label="Wrap long lines" aria-pressed={wrap} title={wrap ? 'Keep long lines on one line' : 'Wrap long lines'}
        onClick={() => setWrap(!wrap)}><WrapText size={13} aria-hidden /></button>
      <button type="button" className="icon-button md-code-copy" aria-label={copied ? 'Copied code' : 'Copy code'} title={copied ? 'Copied' : 'Copy'}
        onClick={() => void copy()}>
        {copied ? <Check size={13} aria-hidden /> : <Copy size={13} aria-hidden />}
      </button>
    </figcaption>
    <pre data-wrap={wrap || undefined}><code>{highlightedCode(code, lang)}</code></pre>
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
        const sibling = lines.findIndex((value, at) => at >= i && value.trim());
        if (i < lines.length && !lines[i].trim() && sibling > i && indentOf(lines[sibling]) === base && !!bullet.exec(lines[sibling])?.[3] === ordered && bullet.test(lines[sibling])) i = sibling;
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
      if (tight && blocks.length) blocks.push(<br key={`gap${blocks.length}`} />);
      blocks.push(tight ? <span key={blocks.length}>{content}</span> : <p key={blocks.length}>{content}</p>);
    }
  }
  return blocks;
}

export function Markdown({ text, document = false }: { text: string; document?: boolean }) {
  let inFence = false;
  const lines = text.split('\n').map((line) => {
    if (fence.test(line)) inFence = !inFence;
    else if (!inFence) return line.replace(/^\t+/, (tabs) => '  '.repeat(tabs.length));
    return line;
  });
  const blocks = blocksOf(lines, document);
  return <div className={document ? "markdown markdown-document" : "message-text markdown"}>{blocks}</div>;
}
