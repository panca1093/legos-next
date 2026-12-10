import { useState } from 'react';
import {
  Check,
  Copy,
  GitBranch,
  MessageSquareWarning,
} from 'lucide-react';
import type { AgentProfile, CodeFile } from '../types/studio';

interface CodeViewerProps {
  file: CodeFile;
  branch: string;
  agents: AgentProfile[];
  onAskKaiFix: () => void;
  onJumpToChat: () => void;
}

function tokenizeLine(line: string, lang: CodeFile['lang']): { text: string; color: string }[] {
  if (lang === 'md') {
    if (line.startsWith('#')) {
      return [{ text: line, color: 'var(--code-kw)' }];
    }
    return [{ text: line || ' ', color: 'var(--ink)' }];
  }

  const out: { text: string; color: string }[] = [];
  const regex =
    /(\/\/.*$)|(\x60[^\x60]*\x60|"[^"]*")|\b(package|import|func|return|if|else|nil|type|interface|struct|const|var|module|go|require)\b|\b(error|err|string|int|Context|HandlerFunc|ResponseWriter|Request|Pinger)\b/g;

  let last = 0;
  let match: RegExpExecArray | null;
  while ((match = regex.exec(line)) !== null) {
    if (match.index > last) {
      out.push({ text: line.slice(last, match.index), color: 'var(--ink)' });
    }
    const color = match[1]
      ? 'var(--code-cm)'
      : match[2]
        ? 'var(--code-str)'
        : match[3]
          ? 'var(--code-kw)'
          : 'var(--code-type)';
    out.push({ text: match[0], color });
    last = regex.lastIndex;
  }
  if (last < line.length) {
    out.push({ text: line.slice(last), color: 'var(--ink)' });
  }
  if (!out.length) {
    out.push({ text: ' ', color: 'var(--ink)' });
  }
  return out;
}

export function CodeViewer({
  file,
  branch,
  agents,
  onAskKaiFix,
  onJumpToChat,
}: CodeViewerProps) {
  const [mode, setMode] = useState<'source' | 'diff'>('source');
  const [selectedLine, setSelectedLine] = useState<number>(
    file.reviewNote ? file.reviewNote.line : 1
  );
  const [copied, setCopied] = useState(false);

  const hasDiff = file.status !== 'clean';
  const effectiveMode = hasDiff ? mode : 'source';
  const reviewAuthor = file.reviewNote
    ? agents.find((a) => a.id === file.reviewNote?.authorId)
    : undefined;

  const handleCopy = () => {
    navigator.clipboard?.writeText(file.lines.join('\n')).catch(() => {});
    setCopied(true);
    setTimeout(() => setCopied(false), 1600);
  };

  const diffRows = (() => {
    if (file.status === 'A') {
      return file.lines.map((line, i) => ({
        kind: 'add' as const,
        oldNum: '',
        newNum: String(i + 1),
        line,
      }));
    }
    const prev = file.previousLines || [];
    const prevSet = new Set(prev);
    const currSet = new Set(file.lines);
    const rows: { kind: 'ctx' | 'del' | 'add'; oldNum: string; newNum: string; line: string }[] = [];
    let o = 1;
    let n = 1;
    // Simple deterministic unified diff for clean presentation
    const maxLen = Math.max(prev.length, file.lines.length);
    for (let i = 0; i < maxLen; i++) {
      const pLine = prev[i];
      const cLine = file.lines[i];
      if (pLine === cLine && cLine !== undefined) {
        rows.push({ kind: 'ctx', oldNum: String(o++), newNum: String(n++), line: cLine });
      } else {
        if (pLine !== undefined && !currSet.has(pLine)) {
          rows.push({ kind: 'del', oldNum: String(o++), newNum: '', line: pLine });
        }
        if (cLine !== undefined && !prevSet.has(cLine)) {
          rows.push({ kind: 'add', oldNum: '', newNum: String(n++), line: cLine });
        } else if (cLine !== undefined && pLine !== cLine) {
          rows.push({ kind: 'ctx', oldNum: String(o++), newNum: String(n++), line: cLine });
        }
      }
    }
    return rows;
  })();

  const statusLabel =
    file.status === 'A' ? 'Added' : file.status === 'M' ? 'Modified' : 'Unchanged';

  return (
    <div className="flex min-h-0 flex-1 flex-col bg-[var(--surface)]">
      {/* File toolbar */}
      <div className="flex flex-wrap items-center justify-between gap-3 border-b border-[var(--border-subtle)] px-5 py-3 text-label">
        <div className="flex min-w-0 items-center gap-2 text-[var(--ink-muted)]">
          <span className="font-mono text-[var(--ink)]">
            payments-api / {file.path}
          </span>
          <span aria-hidden="true">·</span>
          <span
            className={
              file.status === 'A'
                ? 'font-medium text-[var(--ok)]'
                : file.status === 'M'
                  ? 'font-medium text-[var(--warn)]'
                  : 'text-[var(--ink-muted)]'
            }
          >
            {statusLabel}
          </span>
          <span aria-hidden="true">·</span>
          <span>Edited by {file.editedBy}</span>
        </div>

        <div className="flex items-center gap-3">
          <span className="flex items-center gap-1 font-mono text-mono-sm text-[var(--ink-muted)]">
            <GitBranch className="h-3.5 w-3.5" />
            {branch}
          </span>

          {hasDiff ? (
            <div
              role="tablist"
              aria-label="File view mode"
              className="flex items-center rounded-ds-md bg-[var(--surface-subtle)] p-1 border border-[var(--border-subtle)]"
            >
              <button
                type="button"
                role="tab"
                aria-selected={effectiveMode === 'source'}
                onClick={() => setMode('source')}
                className={`rounded-ds-sm px-3 py-1 text-label font-medium transition-colors whitespace-nowrap ${
                  effectiveMode === 'source'
                    ? 'bg-[var(--surface)] text-[var(--ink)] shadow-[var(--shadow-frame)]'
                    : 'text-[var(--ink-muted)] hover:text-[var(--ink)]'
                }`}
              >
                Source
              </button>
              <button
                type="button"
                role="tab"
                aria-selected={effectiveMode === 'diff'}
                onClick={() => setMode('diff')}
                className={`rounded-ds-sm px-3 py-1 text-label font-medium transition-colors whitespace-nowrap ${
                  effectiveMode === 'diff'
                    ? 'bg-[var(--surface)] text-[var(--ink)] shadow-[var(--shadow-frame)]'
                    : 'text-[var(--ink-muted)] hover:text-[var(--ink)]'
                }`}
              >
                Unified diff
              </button>
            </div>
          ) : null}

          <button
            type="button"
            onClick={handleCopy}
            className="flex items-center gap-2 rounded-ds-sm border border-[var(--border-subtle)] px-3 py-1 text-label font-medium text-[var(--ink-secondary)] transition-colors hover:bg-[var(--surface-hover)] hover:text-[var(--ink)] whitespace-nowrap"
          >
            {copied ? (
              <>
                <Check className="h-3.5 w-3.5 text-[var(--ok)]" />
                Copied
              </>
            ) : (
              <>
                <Copy className="h-3.5 w-3.5" />
                Copy
              </>
            )}
          </button>
        </div>
      </div>

      {/* Code viewport */}
      <div className="min-h-0 flex-1 overflow-auto py-3 font-mono text-body leading-6">
        {effectiveMode === 'source' ? (
          <div>
            {file.lines.map((line, index) => {
              const lineNum = index + 1;
              const isAdded =
                file.addedLineNumbers === 'all' ||
                (Array.isArray(file.addedLineNumbers) &&
                  file.addedLineNumbers.includes(lineNum));
              const isSelected = selectedLine === lineNum;
              const hasNoteHere = file.reviewNote?.line === lineNum;

              return (
                <div key={lineNum}>
                  <div
                    onClick={() => setSelectedLine(lineNum)}
                    className={`flex cursor-pointer items-stretch transition-colors ${
                      isSelected
                        ? 'bg-[var(--accent-soft)]'
                        : 'hover:bg-[var(--surface-subtle)]'
                    }`}
                  >
                    <span
                      className={`w-1 shrink-0 ${
                        isAdded ? 'bg-[var(--accent)]' : 'bg-transparent'
                      }`}
                    />
                    <span className="tabular-nums w-12 shrink-0 select-none pr-4 text-right text-label leading-6 text-[var(--ink-muted)]">
                      {lineNum}
                    </span>
                    <span className="min-w-0 flex-1 whitespace-pre pr-6">
                      {tokenizeLine(line, file.lang).map((seg, sIdx) => (
                        <span key={sIdx} style={{ color: seg.color }}>
                          {seg.text}
                        </span>
                      ))}
                    </span>
                  </div>

                  {hasNoteHere && file.reviewNote ? (
                    <div className="mx-12 my-2 rounded-ds-md border border-[var(--warn-border)] bg-[var(--warn-soft)] p-4 font-sans">
                      <div className="flex items-start justify-between gap-3">
                        <div className="flex items-start gap-3">
                          <MessageSquareWarning className="mt-1 h-4 w-4 shrink-0 text-[var(--warn)]" />
                          <div>
                            <div className="flex items-center gap-2 text-label">
                              <span className="font-semibold text-[var(--ink)]">
                                {reviewAuthor?.name || 'Iris'}
                              </span>
                              <span className="text-[var(--ink-muted)]">
                                Review note on line {lineNum}
                              </span>
                            </div>
                            <p className="mt-1 text-body leading-5 text-[var(--ink-secondary)]">
                              {file.reviewNote.text}
                            </p>
                          </div>
                        </div>
                        <div className="flex shrink-0 items-center gap-2">
                          <button
                            type="button"
                            onClick={() => {
                              onAskKaiFix();
                              onJumpToChat();
                            }}
                            className="rounded-ds-sm bg-[var(--accent)] px-3 py-2 text-label font-medium text-[var(--on-accent)] hover:bg-[var(--accent-bright)] whitespace-nowrap dark:bg-[var(--accent)] dark:text-[var(--on-accent)] dark:hover:bg-[var(--accent-bright)]"
                          >
                            Ask Kai to fix
                          </button>
                        </div>
                      </div>
                    </div>
                  ) : null}
                </div>
              );
            })}
          </div>
        ) : (
          <div>
            {diffRows.map((row, idx) => (
              <div
                key={idx}
                className={`flex items-stretch ${
                  row.kind === 'add'
                    ? 'bg-[var(--ok-soft)]'
                    : row.kind === 'del'
                      ? 'bg-[var(--err-soft)]'
                      : ''
                }`}
              >
                <span className="tabular-nums w-10 shrink-0 select-none pr-2 text-right text-label leading-6 text-[var(--ink-muted)]">
                  {row.oldNum}
                </span>
                <span className="tabular-nums w-10 shrink-0 select-none pr-3 text-right text-label leading-6 text-[var(--ink-muted)]">
                  {row.newNum}
                </span>
                <span
                  className={`w-5 shrink-0 select-none text-center font-semibold ${
                    row.kind === 'add'
                      ? 'text-[var(--ok)]'
                      : row.kind === 'del'
                        ? 'text-[var(--err)]'
                        : 'text-[var(--ink-muted)]'
                  }`}
                >
                  {row.kind === 'add' ? '+' : row.kind === 'del' ? '−' : ' '}
                </span>
                <span className="min-w-0 flex-1 whitespace-pre pr-6 text-[var(--ink)]">
                  {row.line || ' '}
                </span>
              </div>
            ))}
          </div>
        )}
      </div>

      {/* Quiet editor meta strip */}
      <div className="flex items-center justify-between border-t border-[var(--border-subtle)] bg-[var(--surface-subtle)] px-5 py-2 text-label text-[var(--ink-muted)]">
        <div className="flex items-center gap-3 font-mono tabular-nums">
          <span>Ln {selectedLine}</span>
          <span aria-hidden="true">·</span>
          <span>{file.lines.length} lines</span>
          <span aria-hidden="true">·</span>
          <span>{file.lang === 'go' ? 'Go' : file.lang === 'md' ? 'Markdown' : 'Go Module'}</span>
          <span aria-hidden="true">·</span>
          <span>UTF-8</span>
        </div>
        <button
          type="button"
          onClick={onJumpToChat}
          className="font-medium text-[var(--accent)] hover:underline whitespace-nowrap"
        >
          Back to session thread
        </button>
      </div>
    </div>
  );
}
