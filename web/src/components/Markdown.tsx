import type { ReactNode } from 'react';
import { highlightedCode } from './CodeEditor';

const inline = (text: string): ReactNode[] => text.split(/(`[^`]+`|\*\*[^*]+\*\*)/).map((part, index) => {
  if (part.length > 2 && part.startsWith('`') && part.endsWith('`')) return <code key={index}>{part.slice(1, -1)}</code>;
  if (part.length > 4 && part.startsWith('**') && part.endsWith('**')) return <strong key={index}>{part.slice(2, -2)}</strong>;
  return part;
});

const cells = (line: string) => line.trim().replace(/^\|/, '').replace(/\|$/, '').split('|').map((cell) => cell.trim());
const isSeparator = (line = '') => line.includes('-') && /^\s*\|?\s*:?-{2,}:?\s*(\|\s*:?-{2,}:?\s*)*\|?\s*$/.test(line);
const bullet = /^\s*(?:[-*]|\d+\.)\s+/;
const heading = /^#{1,6}\s/;

export function Markdown({ text }: { text: string }) {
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
      blocks.push(<figure className="md-code" key={blocks.length}>{lang && <figcaption>{lang}</figcaption>}<pre><code>{highlightedCode(body.join('\n'), lang)}</code></pre></figure>);
    } else if (startsTable(i)) {
      const head = cells(line);
      const rows: string[][] = [];
      const piped = line.trim().startsWith('|');
      for (i += 2; i < lines.length && (piped ? lines[i].trim().startsWith('|') : lines[i].includes('|')); i++) rows.push(cells(lines[i]));
      blocks.push(<div className="md-table" key={blocks.length}><table>
        <thead><tr>{head.map((cell, index) => <th key={index}>{inline(cell)}</th>)}</tr></thead>
        <tbody>{rows.map((row, r) => <tr key={r}>{head.map((_, index) => <td key={index}>{inline(row[index] || '')}</td>)}</tr>)}</tbody>
      </table></div>);
    } else if (bullet.test(line)) {
      const ordered = /^\s*\d/.test(line);
      const start = ordered ? parseInt(line.trim(), 10) : undefined;
      const items: string[] = [];
      for (; i < lines.length && bullet.test(lines[i]) && /^\s*\d/.test(lines[i]) === ordered; i++) items.push(lines[i].replace(bullet, ''));
      const list = items.map((item, index) => <li key={index}>{inline(item)}</li>);
      blocks.push(ordered ? <ol start={start} key={blocks.length}>{list}</ol> : <ul key={blocks.length}>{list}</ul>);
    } else if (heading.test(line)) {
      blocks.push(<p className="md-heading" key={blocks.length}>{inline(line.replace(/^#+\s+/, ''))}</p>);
      i++;
    } else if (!line.trim()) {
      i++;
    } else {
      const para: string[] = [];
      for (; i < lines.length && lines[i].trim() && !lines[i].startsWith('```') && !bullet.test(lines[i]) && !heading.test(lines[i]) && !startsTable(i); i++) para.push(lines[i]);
      blocks.push(<p key={blocks.length}>{para.flatMap((value, index) => index ? [<br key={`br${index}`} />, ...inline(value)] : inline(value))}</p>);
    }
  }
  return <div className="message-text markdown">{blocks}</div>;
}
