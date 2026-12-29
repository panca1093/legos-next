import { Button, DiffView, Icon, Segmented } from 'virtual:legos-design-system';
import { ChevronDown, ChevronRight } from 'lucide-react';
import { useEffect, useMemo, useRef, useState } from 'react';
import type { Client } from '../../lib/client';
import { changeName, patchRows, previewUrl, usePreview, type DiffFile, type SourceFile, type Worktree, type WorktreeDiff } from '../../lib/code';
import { CodeEditor, languageName, type ReviewNote } from './CodeEditor';

const FILE_MODES = [{ value: 'source', label: 'Source' }, { value: 'diff', label: 'Unified diff' }];
const DIFF_ROWS_PER_PAGE = 600;
const NO_NOTES: readonly ReviewNote[] = [];

export function CodeViewer({ api, worktree, path, at, refresh, diff, notes = NO_NOTES, onBack }: {
  api: Client;
  worktree: Worktree;
  path: string;
  at?: number;
  refresh: number;
  diff?: WorktreeDiff;
  notes?: readonly ReviewNote[];
  onBack?: () => void;
}) {
  const [mode, setMode] = useState('source');
  const [line, setLine] = useState(1);
  const source = usePreview<SourceFile>(api, previewUrl(worktree.id, 'file', { path }), refresh);
  const change = diff?.files.find((file) => file.path === path);
  const patch = change?.patch;
  const added = useMemo(() => new Set(patch ? patchRows(patch)
    .flatMap(({ kind, next }) => kind === 'add' && next !== undefined ? [next] : []) : []), [patch]);
  const showingDiff = !!change && mode === 'diff';
  const content = source?.data?.content;
  return <section className="code-viewer" aria-label={path}>
    <div className="code-toolbar">
      <div className="code-title">
        <span className="truncate font-mono" title={`${worktree.repo} / ${path}`}>{worktree.repo} / {path}</span>
        {diff && <span className="code-change" data-change={change?.change}>{change ? changeName[change.change] || change.change : 'Unchanged'}</span>}
      </div>
      <div className="code-actions">
        <BranchLabel branch={worktree.branch} />
        {change && <Segmented label="File view mode" options={FILE_MODES}
          value={showingDiff ? 'diff' : 'source'} onChange={setMode} />}
        <CopyButton content={showingDiff ? change.patch : content} />
      </div>
    </div>
    {showingDiff ? <FileDiff file={change} />
      : content !== undefined ? <CodeEditor content={content} language={source.data?.language} added={added} notes={notes} at={at} onLine={setLine} onBack={onBack} />
      : <p className="code-preview-state code-view-message" role={source?.error ? 'alert' : 'status'}>{source?.error || 'Loading file…'}</p>}
    <div className="code-footer">
      {content !== undefined ? <div className="code-metadata">Ln {line} · {Math.max(1, content.split('\n').length - Number(content.endsWith('\n')))} lines · {languageName(source.data?.language || '')} · UTF-8</div> : <span />}
      {onBack && <Button variant="ghost" size="sm" onClick={onBack}>Back to session thread</Button>}
    </div>
  </section>;
}

export function CandidateDiff({ title, worktree, diff, error, onBack }: {
  title: string;
  worktree: Worktree;
  diff?: WorktreeDiff;
  error?: string;
  onBack?: () => void;
}) {
  const [selected, setSelected] = useState('');
  const file = diff?.files.find(({ path }) => path === selected) || diff?.files[0];
  return <section className="code-viewer" aria-label={`Diff for ${title}`}>
    <div className="code-toolbar">
      <div className="code-title"><span className="truncate font-mono" title={title}>{title}</span></div>
      <div className="code-actions">
        <BranchLabel branch={worktree.branch} />
        <CopyButton content={file?.patch} />
      </div>
    </div>
    {file && <div className="code-toolbar code-diff-files">
      <select aria-label="Changed file" value={file.path} onChange={(event) => setSelected(event.target.value)}>
        {diff?.files.map(({ path, change }) => <option key={path} value={path}>{change} · {path}</option>)}
      </select>
    </div>}
    {file ? <FileDiff key={file.path} file={file} /> :
      <p className="code-preview-state code-view-message" role={error ? 'alert' : 'status'}>
        {error || (diff ? 'No changes against the base commit.' : 'Loading diff…')}
      </p>}
    <div className="code-footer">
      {diff ? <div className="code-title code-metadata"><span>{diff.files.length} changed</span><DiffCounts added={diff.added} removed={diff.removed} /></div> : <span />}
      {onBack && <Button variant="ghost" size="sm" onClick={onBack}>Back to session thread</Button>}
    </div>
  </section>;
}

function FileDiff({ file }: { file: DiffFile }) {
  const [page, setPage] = useState(0);
  const viewport = useRef<HTMLDivElement>(null);
  const lines = useMemo(() => patchRows(file.patch).map((row) => {
    const t: '+' | '-' | undefined = row.kind === 'add' ? '+' : row.kind === 'remove' ? '-' : undefined;
    return {
      n: row.next ?? row.old,
      t,
      code: row.next !== undefined || row.old !== undefined ? row.text.slice(1) : row.text,
    };
  }), [file.patch]);
  const pages = Math.ceil(lines.length / DIFF_ROWS_PER_PAGE);
  const current = Math.min(page, pages - 1);
  const start = current * DIFF_ROWS_PER_PAGE;

  function goTo(next: number) {
    setPage(next);
    viewport.current?.scrollTo({ top: 0 });
  }

  return <div className="file-diff">
    {pages > 1 && <div className="diff-pagination">
      <span className="code-metadata">Page {current + 1} of {pages}</span>
      <Button variant="ghost" size="sm" icon="arrowLeft" disabled={!current} onClick={() => goTo(current - 1)}>Previous</Button>
      <Button variant="ghost" size="sm" trailing="arrowRight" disabled={current + 1 === pages} onClick={() => goTo(current + 1)}>Next</Button>
    </div>}
    <div className="diff-viewport" role="region" aria-label="Unified diff content" tabIndex={0} ref={viewport}>
      <DiffView path={file.path} lines={lines.slice(start, start + DIFF_ROWS_PER_PAGE)} />
    </div>
  </div>;
}

export function ChangesCard({ api, worktreeId, sessionId, refresh, busy, turn }: { api: Client; worktreeId: string; sessionId: string; refresh?: string; busy: boolean; turn?: string }) {
  const url = previewUrl(worktreeId, 'diff', { session_id: sessionId });
  const first = usePreview<WorktreeDiff>(api, url)?.data;
  const fetched = usePreview<WorktreeDiff>(api, url, refresh)?.data;
  const last = useRef<{ before?: WorktreeDiff; now?: WorktreeDiff; turn?: string }>({ turn });
  const [seen, setSeen] = useState(last.current);
  const [open, setOpen] = useState<string>();
  useEffect(() => {
    if (busy || !fetched || fetched === last.current.now) return;
    last.current = { before: last.current.turn !== turn ? last.current.now : last.current.before, now: fetched, turn };
    setSeen(last.current);
  }, [busy, fetched, turn]);
  const [worked, setWorked] = useState(false);
  useEffect(() => { if (busy) setWorked(true); }, [busy]);
  const { now } = seen;
  // A new message cancels the running request, so the diff from the start is asked for on its own.
  const before = seen.before ?? (worked ? first : undefined);
  const files = useMemo(() => {
    if (!now) return [];
    if (!before) return now.files;
    const was = new Map(before.files.map((file) => [file.path, file.patch]));
    return now.files.filter((file) => was.get(file.path) !== file.patch);
  }, [before, now]);
  if (busy || !files.length) return null;
  const added = files.reduce((sum, file) => sum + file.added, 0);
  const removed = files.reduce((sum, file) => sum + file.removed, 0);
  return <section className="changes-card" aria-label="Changed files">
    <div className="code-title code-metadata"><span>{files.length} changed {files.length === 1 ? 'file' : 'files'}{before ? ' this turn' : ''}</span><DiffCounts added={added} removed={removed} /></div>
    {files.map((file) => <div key={file.path}>
      <button type="button" className="tool-step" aria-expanded={open === file.path} onClick={() => setOpen(open === file.path ? undefined : file.path)}>
        <span className="tool-step-kind">{changeName[file.change] || file.change}</span>
        <span className="tool-step-title" title={file.path}>{file.path}</span>
        <DiffCounts added={file.added} removed={file.removed} />
        {open === file.path ? <ChevronDown size={12} aria-hidden /> : <ChevronRight size={12} aria-hidden />}
      </button>
      {open === file.path && <FileDiff file={file} />}
    </div>)}
  </section>;
}

function BranchLabel({ branch }: { branch?: string }) {
  return branch ? <span className="code-branch" title={branch}><Icon name="branch" size={14} /><span className="truncate">{branch}</span></span> : null;
}

function DiffCounts({ added, removed }: { added: number; removed: number }) {
  return <div className="code-metadata code-counts" aria-label={`${added} added, ${removed} removed`}>
    <span>+{added}</span><span>−{removed}</span>
  </div>;
}

function CopyButton({ content }: { content?: string }) {
  const [state, setState] = useState('');
  useEffect(() => {
    if (!state) return;
    const timer = setTimeout(() => setState(''), 1600);
    return () => clearTimeout(timer);
  }, [state]);
  async function copy() {
    if (content === undefined) return;
    try {
      await navigator.clipboard.writeText(content);
      setState('Copied');
    } catch {
      setState('Copy failed');
    }
  }
  return <><Button variant="quiet" size="sm" icon={state === 'Copied' ? 'check' : 'copy'}
    onClick={() => void copy()} disabled={content === undefined}>{state || 'Copy'}</Button>
    <span className="sr-only" role="status">{state}</span></>;
}
