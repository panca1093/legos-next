import { ChevronDown, ChevronRight, ExternalLink, FileCode2, Folder, GitBranch, Search } from 'lucide-react';
import { useDeferredValue, useMemo, useState } from 'react';
import type { Client, Schema } from '../lib/client';
import { changeName, previewUrl, usePreview, type DiffFile, type FileListing, type Worktree, type WorktreeDiff } from '../lib/code';

type DirectoryProps = {
  api: Client;
  id: string;
  path: string;
  filter: string;
  refresh: number;
  modified: ReadonlyMap<string, DiffFile>;
  selected?: string;
  onOpen: (path: string) => void;
};

export function Explorer({ api, worktree, diff, refresh, selected, onOpen, choices, onChoose, otherSources }: {
  api: Client;
  worktree: Worktree;
  diff?: WorktreeDiff;
  refresh: number;
  selected?: string;
  onOpen: (path: string) => void;
  choices: Worktree[];
  onChoose: (id: string) => void;
  otherSources: Schema['Source'][];
}) {
  const [filter, setFilter] = useState('');
  const search = useDeferredValue(filter.trim());
  const modified = useMemo(() => new Map(diff?.files.map((file) => [file.path, file])), [diff]);
  const path = worktree.external ? 'Local checkout' : worktree.path?.split(/[/\\]/).slice(-2).join('/');
  return <div className="explorer">
    <div className="explorer-context">
      <div className="explorer-title">
        <strong className="truncate" title={worktree.repo}>{worktree.repo}</strong>
        {worktree.branch && <span className="code-branch" title={worktree.branch}><GitBranch size={14} aria-hidden /><span className="truncate">{worktree.branch}</span></span>}
      </div>
      {(path || diff) && <p className="code-metadata explorer-path" title={path}>
        {path && <span className="truncate">{path}</span>}
        {diff && <span className="shrink-0">{path && '· '}{diff.files.length} changed</span>}
      </p>}
      {choices.length > 1 && <select aria-label="Worktree" value={worktree.id} onChange={(event) => onChoose(event.target.value)}>
        {choices.map((choice) => <option key={choice.id} value={choice.id}>{choice.repo} / {choice.branch || 'Detached checkout'}</option>)}
      </select>}
    </div>
    <label className="explorer-search">
      <Search size={14} aria-hidden />
      <input type="search" aria-label="Filter files" placeholder="Filter files…" value={filter} onChange={(event) => setFilter(event.target.value)} />
    </label>
    <Directory api={api} id={worktree.id} path="" filter={search} refresh={refresh} modified={modified} selected={selected} onOpen={onOpen} />
    {otherSources.length > 0 && <section className="explorer-sources" aria-label="Other space sources">
      <h3>Other space sources</h3>
      {otherSources.map((source) => {
        const location = source.url || source.path;
        const label = <><span className="truncate">{source.name}</span>
          <small className="truncate">{source.kind}{location && ` · ${location}`}</small></>;
        return source.url && /^https?:\/\//i.test(source.url)
          ? <a key={source.id} className="explorer-source" href={source.url} target="_blank" rel="noreferrer" title={location}>
              {label}<ExternalLink size={14} aria-hidden />
            </a>
          : <div key={source.id} className="explorer-source" title={location}>{label}</div>;
      })}
    </section>}
  </div>;
}

function Directory({ api, id, path, filter, refresh, modified, selected, onOpen }: DirectoryProps) {
  const [expanded, setExpanded] = useState<ReadonlyMap<string, boolean>>(new Map());
  const [collapsedInSearch, setCollapsedInSearch] = useState<ReadonlySet<string>>(new Set());
  const listing = usePreview<FileListing>(api, previewUrl(id, 'files', { path, ...(filter ? { filter } : {}) }), refresh);
  if (!listing) return <p className="code-preview-state" role="status">Loading files…</p>;
  if (listing.error) return <p className="code-preview-state" role="alert">{listing.error}</p>;
  const entries = listing.data?.entries || [];
  if (!entries.length) return <p className="code-preview-state">{filter ? 'No matching files.' : 'No files in this worktree.'}</p>;
  return <ul className="explorer-list" aria-label={path || 'Worktree files'}>
    {entries.map(({ name, kind }) => {
      const child = path ? `${path}/${name}` : name;
      if (kind === 'dir') {
        const open = filter ? !collapsedInSearch.has(child) : (expanded.get(child) ?? Boolean(selected?.startsWith(`${child}/`)));
        const toggle = (items: ReadonlySet<string>) => {
          const update = new Set(items);
          if (open) update.add(child);
          else update.delete(child);
          return update;
        };
        return <li key={child}>
          <button type="button" className="explorer-row" aria-expanded={open} onClick={() => {
            if (filter) setCollapsedInSearch(toggle);
            else setExpanded((items) => new Map(items).set(child, !open));
          }}>
            {open ? <ChevronDown size={14} aria-hidden /> : <ChevronRight size={14} aria-hidden />}
            <Folder size={14} aria-hidden /><span className="truncate" title={name}>{name}/</span>
          </button>
          {open && <Directory api={api} id={id} path={child} filter={filter} refresh={refresh} modified={modified} selected={selected} onOpen={onOpen} />}
        </li>;
      }
      const change = modified.get(child)?.change;
      return <li key={child}>
        <button type="button" className="explorer-row explorer-file" onClick={() => onOpen(child)}
          aria-current={selected === child ? 'true' : undefined} title={child}>
          <FileCode2 size={14} aria-hidden /><span className="truncate">{name}</span>
          {change && <span className="code-change" data-change={change} aria-label={changeName[change] || change}>{change}</span>}
        </button>
      </li>;
    })}
  </ul>;
}
