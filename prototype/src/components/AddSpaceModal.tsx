import { useEffect, useRef, useState } from 'react';
import { ArrowLeft, Check, Folder, FolderGit2, Layers, Link2, Plus, User, X } from 'lucide-react';
import type { AgentProfile, WorkspaceSpace } from '../types/studio';
import tokens from '../../../design/system/tokens.json';
import { BTN, FOCUS } from './OnboardingV3';

type Repo = { name: string; remoteUrl: string; defaultBranch: string };

interface AddSpaceModalProps {
  defaultSpaceId?: string;
  spaces: WorkspaceSpace[];
  agents: AgentProfile[];
  dark: boolean;
  onClose: () => void;
  onAddSpace: (space: WorkspaceSpace, initialRepo?: Repo) => void;
  onAddRepoToSpace: (spaceId: string, repo: Repo) => void;
}

const sources = [
  { id: 'local', title: 'Local folder', icon: Folder },
  { id: 'clone', title: 'Clone URL', icon: Link2 },
  { id: 'create', title: 'New repo', icon: Plus },
] as const;

export const colors = ['teal', 'blue', 'indigo', 'orange', 'slate'] as const;
export const emblemTokens = Object.fromEntries(tokens.color.tokens.flatMap(({ name, value }) =>
  name.startsWith('emblem-') && typeof value === 'object' ? [[name, value]] : []));
const folders = ['/home/studio/projects/billing-api', '/home/studio/projects/studio-web'];
export const frame = 'm-auto w-[calc(100%-var(--space-8))] max-w-[460px] rounded-ds-lg border border-[var(--line-strong)] bg-[var(--surface)] text-[var(--ink)] shadow-[var(--shadow-pop)] backdrop:bg-[var(--scrim)]';
export const header = 'flex items-center justify-between gap-2 px-5 pb-2 pt-4';
export const fields = 'grid min-h-0 gap-4 overflow-y-auto px-5 pb-4 pt-2';
export const footer = 'flex items-center justify-between gap-2 px-5 pb-4 pt-3';
const label = 'grid gap-1 text-label font-medium text-[var(--muted)]';
const field = `min-w-0 rounded-ds-md border border-[var(--line)] bg-[var(--surface-2)] px-3 py-2 text-body text-[var(--ink)] ${FOCUS}`;

export function SpaceIdentityFields({ theme, badge, name, onName, color, onColor, description, onDescription }: {
  theme: 'light' | 'dark';
  badge: string;
  name: string;
  onName: (name: string) => void;
  color: (typeof colors)[number];
  onColor: (color: (typeof colors)[number]) => void;
  description: string;
  onDescription: (description: string) => void;
}) {
  const ink = emblemTokens['emblem-ink'][theme];
  return <>
    <div className="grid grid-cols-[auto_minmax(0,1fr)] items-end gap-3">
      <span aria-hidden className="grid h-10 w-10 place-items-center rounded-ds-md text-body font-semibold" style={{ backgroundColor: emblemTokens[`emblem-${color}`][theme], color: ink }}>
        {badge}
      </span>
      <label className={label}>Space name
        <input className={field} maxLength={64} value={name} placeholder="e.g. Studio launch" onChange={(event) => onName(event.target.value)} />
      </label>
    </div>
    <div role="radiogroup" aria-label="Color" className="flex items-center gap-2 text-label font-medium text-[var(--muted)]">
      <span className="mr-1">Color</span>
      {colors.map((item) => <button key={item} type="button" role="radio"
        aria-label={item} aria-checked={color === item} onClick={() => onColor(item)}
        className={`grid h-[22px] w-[22px] place-items-center rounded-full ${FOCUS} ${color === item ? 'outline outline-offset-2 outline-[var(--ink)]' : ''}`}
        style={{ backgroundColor: emblemTokens[`emblem-${item}`][theme], color: ink }}>
        {color === item && <Check size={12} />}
      </button>)}
    </div>
    <label className={label}>Description (optional)
      <input className={field} maxLength={280} value={description} placeholder="Website and launch checklist" onChange={(event) => onDescription(event.target.value)} />
    </label>
  </>;
}

function FolderDialog({ start, onClose, onPick }: { start: string; onClose: () => void; onPick: (path: string) => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [selected, setSelected] = useState(start);
  useEffect(() => { dialog.current?.showModal(); }, []);
  function close() {
    dialog.current?.close();
    onClose();
  }

  return <dialog ref={dialog} className={frame} aria-labelledby="prototype-folder-title" onCancel={(event) => {
    event.preventDefault();
    close();
  }}>
    <header className={header}><h2 id="prototype-folder-title" className="text-title font-semibold">Choose repository folder</h2></header>
    <div className={fields}>
      <div className="grid gap-2 rounded-ds-md border border-[var(--line)] bg-[var(--surface-2)] p-2">
        <div className="flex items-center justify-between gap-2 px-2">
          {selected && <button type="button" className={BTN.ghost} onClick={() => setSelected('')}>Parent folder</button>}
          <span className="truncate text-mono" title={selected}>{selected || '/home/studio/projects'}</span>
          {selected && <button type="button" className={BTN.accent} onClick={() => { dialog.current?.close(); onPick(selected); }}>Use this repository</button>}
        </div>
        <ul>
          {!selected && folders.map((path) => <li key={path}>
            <button type="button" className={BTN.ghost} onClick={() => setSelected(path)}>
              <FolderGit2 size={14} />{path.split('/').at(-1)}
            </button>
          </li>)}
        </ul>
      </div>
    </div>
    <footer className={footer}>
      <button type="button" className={BTN.ghost} onClick={close}><ArrowLeft size={14} />Back</button>
      <button type="button" className={BTN.ghost} onClick={close}>Cancel</button>
    </footer>
  </dialog>;
}

export function AddSpaceModal({ defaultSpaceId, spaces, agents, dark, onClose, onAddSpace, onAddRepoToSpace }: AddSpaceModalProps) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [mode, setMode] = useState(defaultSpaceId ? 'repo' : 'space');
  const [spaceId, setSpaceId] = useState(defaultSpaceId || spaces[0]?.id || '');
  const [spaceName, setSpaceName] = useState('');
  const [description, setDescription] = useState('');
  const [color, setColor] = useState<(typeof colors)[number]>('teal');
  const [budget, setBudget] = useState('');
  const [picked, setPicked] = useState(() => agents.map((agent) => agent.id));
  const [withRepo, setWithRepo] = useState(false);
  const [sourceMode, setSourceMode] = useState<(typeof sources)[number]['id']>('local');
  const [browsing, setBrowsing] = useState(false);
  const [repoPath, setRepoPath] = useState('');
  const [cloneUrl, setCloneUrl] = useState('');
  const [cloneName, setCloneName] = useState('');
  const [clonePath, setClonePath] = useState('');
  const [createName, setCreateName] = useState('');
  const [createBranch, setCreateBranch] = useState('main');
  const [createPath, setCreatePath] = useState('');

  useEffect(() => { dialog.current?.showModal(); }, []);

  const theme = dark ? 'dark' : 'light';
  const derivedName = cloneUrl.trim().replace(/\/+$/, '').replace(/\.git$/i, '').split(/[/:]/).filter(Boolean).at(-1) || 'repository';
  const repo = sourceMode === 'local'
    ? (repoPath ? { name: repoPath.split('/').at(-1) || repoPath, remoteUrl: repoPath, defaultBranch: 'main' } : undefined)
    : sourceMode === 'clone'
      ? (cloneUrl.trim() ? { name: cloneName.trim() || derivedName, remoteUrl: cloneUrl.trim(), defaultBranch: 'main' } : undefined)
      : (createName.trim() ? { name: createName.trim(), remoteUrl: '', defaultBranch: createBranch.trim() || 'main' } : undefined);

  function submit(event: React.FormEvent) {
    event.preventDefault();
    if (mode === 'repo') {
      if (!repo || !spaceId) return;
      onAddRepoToSpace(spaceId, repo);
    } else {
      const name = spaceName.trim();
      if (!name) return;
      const initialRepo = withRepo ? repo : undefined;
      onAddSpace({
        id: `space-${Date.now()}`, name, icon: name.slice(0, 2).toUpperCase(), color: emblemTokens[`emblem-${color}`][theme],
        description: description.trim(), docCount: 0, linkCount: 0, spentUsd: 0, active: true,
        budgetLimitUsd: Number(budget) || 0,
        repos: initialRepo ? [{ ...initialRepo, id: `repo-${Date.now()}`, activeWorktrees: [], mergedBranches: [] }] : [],
      }, initialRepo);
    }
    onClose();
  }

  return <>
    <dialog ref={dialog} className={frame} aria-labelledby="prototype-workspace-title" onCancel={(event) => {
      event.preventDefault();
      onClose();
    }}>
      <form className="flex max-h-[90dvh] flex-col" onSubmit={submit}>
        <header className={header}>
          <h2 id="prototype-workspace-title" className="flex items-center gap-2 text-title font-semibold">
            {mode === 'space' ? <Layers size={18} /> : <FolderGit2 size={18} />}
            {mode === 'space' ? 'New space' : 'Add repository'}
          </h2>
          <button type="button" className={BTN.ghost} aria-label="Close modal" onClick={onClose}><X size={16} /></button>
        </header>

        <div className={fields}>
          {mode === 'space' ? <>
            <SpaceIdentityFields theme={theme} badge={spaceName.trim().slice(0, 2).toUpperCase() || 'SP'} name={spaceName} onName={setSpaceName}
              color={color} onColor={setColor} description={description} onDescription={setDescription} />
            {agents.length > 0 && <div className="flex flex-wrap items-center justify-between gap-3 text-label font-medium text-[var(--muted)]">
              <span>{agents.length === 1 ? 'Assigned agent' : 'Assigned agents'}</span>
              <div role="group" aria-label="Assigned agents" className="flex flex-wrap gap-1">
                {agents.map((agent) => <button key={agent.id} type="button" aria-pressed={picked.includes(agent.id)}
                  className={`inline-flex items-center gap-1 rounded-ds-pill border px-2 py-1 text-body-sm ${FOCUS} ${picked.includes(agent.id) ? 'border-[var(--line)] bg-[var(--surface-2)] text-[var(--ink)]' : 'border-transparent'}`}
                  onClick={() => setPicked(picked.includes(agent.id) ? picked.filter((id) => id !== agent.id) : [...picked, agent.id])}>
                  <User size={14} />{agent.name}
                </button>)}
              </div>
            </div>}
            <details className="text-body-sm text-[var(--ink-2)]">
              <summary className={`cursor-pointer font-medium ${FOCUS}`}>Monthly budget · {budget.trim() ? `$${budget.trim()}` : 'No limit'}</summary>
              <label className={`mt-2 ${label}`}>Monthly cap (USD)
                <input className={field} inputMode="decimal" value={budget} placeholder="No limit" onChange={(event) => setBudget(event.target.value)} />
              </label>
            </details>
            <label className="flex cursor-pointer items-center gap-2 border-t border-[var(--line)] pt-4 text-body-sm font-medium">
              <input type="checkbox" checked={withRepo} className="h-4 w-4 accent-[var(--accent)]" onChange={(event) => setWithRepo(event.target.checked)} />
              <FolderGit2 size={15} />Add a repository<span className="ml-auto font-normal text-[var(--muted)]">Optional</span>
            </label>
          </> : <label className={label}>Space
            <select className={field} value={spaceId} required onChange={(event) => setSpaceId(event.target.value)}>
              {spaces.map((space) => <option key={space.id} value={space.id}>{space.name}</option>)}
            </select>
          </label>}

          {(mode === 'repo' || withRepo) && <div className="grid gap-3">
            <div className="grid grid-cols-3 gap-2" role="radiogroup" aria-label="Repository source">
              {sources.map(({ id, title, icon: Icon }) => <button type="button" key={id} role="radio" aria-checked={id === sourceMode}
                className={`grid justify-items-center gap-2 rounded-ds-md border px-2 py-3 text-body-sm font-medium ${FOCUS} ${id === sourceMode ? 'border-[var(--accent)] bg-[var(--accent-tint)] text-[var(--accent)]' : 'border-[var(--line)] bg-[var(--surface-2)] text-[var(--ink-2)]'}`}
                onClick={() => setSourceMode(id)}><Icon size={18} />{title}</button>)}
            </div>
            {sourceMode === 'local' ? <div className={label}><span id="repo-folder-label">Repository folder</span>
              <button type="button" aria-labelledby="repo-folder-label" title={repoPath || undefined} className={`flex items-center gap-2 text-left ${field}`} onClick={() => setBrowsing(true)}>
                <Folder size={14} />
                <span className={`flex-1 truncate ${repoPath ? 'text-mono text-[var(--ink)]' : 'text-[var(--muted)]'}`}>{repoPath || 'Choose a folder…'}</span>
                <span className="text-label font-medium text-[var(--accent)]">Browse</span>
              </button>
            </div> : sourceMode === 'clone' ? <>
              <label className={label}>Repository URL
                <input className={field} value={cloneUrl} placeholder="https://github.com/org/repo.git or git@github.com:org/repo.git" onChange={(event) => setCloneUrl(event.target.value)} />
              </label>
              <div className="grid grid-cols-2 gap-3">
                <label className={label}>Name (optional)
                  <input className={field} value={cloneName} placeholder={cloneUrl ? derivedName : 'e.g. payments-api'} onChange={(event) => setCloneName(event.target.value)} />
                </label>
                <label className={label}>Destination path (optional)
                  <input className={field} value={clonePath} placeholder="Default daemon repos folder" onChange={(event) => setClonePath(event.target.value)} />
                </label>
              </div>
            </> : <>
              <div className="grid grid-cols-2 gap-3">
                <label className={label}>Repository name
                  <input className={field} value={createName} placeholder="e.g. billing-api" onChange={(event) => setCreateName(event.target.value)} />
                </label>
                <label className={label}>Default branch
                  <input className={field} value={createBranch} placeholder="main" onChange={(event) => setCreateBranch(event.target.value)} />
                </label>
              </div>
              <label className={label}>Destination path (optional)
                <input className={field} value={createPath} placeholder="Default daemon repos folder" onChange={(event) => setCreatePath(event.target.value)} />
              </label>
            </>}
          </div>}
        </div>

        <footer className={footer}>
          {mode === 'space' && spaces.length > 0 && <button type="button" className={BTN.ghost} onClick={() => setMode('repo')}>Add repository instead</button>}
          {mode === 'repo' && !defaultSpaceId && <button type="button" className={BTN.ghost} onClick={() => setMode('space')}>New space instead</button>}
          <div className="ml-auto flex items-center gap-2">
            <button type="button" className={BTN.ghost} onClick={onClose}>Cancel</button>
            <button type="submit" className={BTN.accent} disabled={mode === 'repo' ? !repo || !spaceId : !spaceName.trim()}>
              {mode === 'space' ? 'Create space' : 'Add repository'}
            </button>
          </div>
        </footer>
      </form>
    </dialog>
    {browsing && <FolderDialog start={repoPath} onClose={() => setBrowsing(false)} onPick={(path) => {
      setRepoPath(path);
      setBrowsing(false);
    }} />}
  </>;
}
