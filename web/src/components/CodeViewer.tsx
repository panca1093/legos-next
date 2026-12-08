import { Check, Copy, GitBranch } from 'lucide-react';
import { useEffect, useMemo, useState } from 'react';
import type { Client } from '../lib/client';
import { changeName, patchRows, previewUrl, usePreview, type SourceFile, type Worktree, type WorktreeDiff } from '../lib/code';
import { CodeEditor, languageName, type ReviewNote } from './CodeEditor';

const NO_NOTES: readonly ReviewNote[] = [];

export function CodeViewer({ api, worktree, path, refresh, diff, notes = NO_NOTES, onBack }: {
  api: Client;
  worktree: Worktree;
  path: string;
  refresh: number;
  diff?: WorktreeDiff;
  notes?: readonly ReviewNote[];
  onBack?: () => void;
}) {
  const [mode, setMode] = useState<'source' | 'diff'>('source');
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
        {change && <div className="code-modes" role="group" aria-label="File view mode">
          <button type="button" aria-pressed={!showingDiff} onClick={() => setMode('source')}>Source</button>
          <button type="button" aria-pressed={showingDiff} onClick={() => setMode('diff')}>Unified diff</button>
        </div>}
        <CopyButton content={showingDiff ? change.patch : content} />
      </div>
    </div>
    {showingDiff ? <CodeEditor content={change.patch} diff onLine={setLine} />
      : content !== undefined ? <CodeEditor content={content} language={source.data?.language} added={added} notes={notes} onLine={setLine} />
      : <p className="code-preview-state code-view-message" role={source?.error ? 'alert' : 'status'}>{source?.error || 'Loading file…'}</p>}
    <div className="code-footer">
      {showingDiff ? <DiffCounts added={change.added} removed={change.removed} /> :
        content !== undefined ? <div className="code-metadata">Ln {line} · {Math.max(1, content.split('\n').length - Number(content.endsWith('\n')))} lines · {languageName(source.data?.language || '')} · UTF-8</div> : <span />}
      {onBack && <button type="button" onClick={onBack}>Back to session thread</button>}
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
      <DiffCounts added={file.added} removed={file.removed} />
    </div>}
    {file ? <CodeEditor content={file.patch} diff /> :
      <p className="code-preview-state code-view-message" role={error ? 'alert' : 'status'}>
        {error || (diff ? 'No changes against the base commit.' : 'Loading diff…')}
      </p>}
    <div className="code-footer">
      {diff ? <div className="code-title code-metadata"><span>{diff.files.length} changed</span><DiffCounts added={diff.added} removed={diff.removed} /></div> : <span />}
      {onBack && <button type="button" onClick={onBack}>Back to session thread</button>}
    </div>
  </section>;
}

function BranchLabel({ branch }: { branch?: string }) {
  return branch ? <span className="code-branch" title={branch}><GitBranch size={14} aria-hidden /><span className="truncate">{branch}</span></span> : null;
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
  return <><button type="button" className="code-copy" onClick={() => void copy()} disabled={content === undefined}>
    {state === 'Copied' ? <Check size={14} aria-hidden /> : <Copy size={14} aria-hidden />}
    <span>{state || 'Copy'}</span>
  </button><span className="sr-only" role="status">{state}</span></>;
}
