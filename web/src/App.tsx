import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { CircleAlert, Moon, Sun, X } from 'lucide-react';
import { Onboarding } from './components/Onboarding';
import { ChatThread, PermissionCard } from './components/ChatThread';
import { NavRail } from './components/NavRail';
import { ResizeHandle } from './components/ResizeHandle';
import { WorkbenchBar } from './components/WorkbenchBar';
import { agentTab, sessionTab, WorkspaceSidebar, type Tree } from './components/WorkspaceSidebar';
import { ApiError, Client, clearPairing, errorText, loadPairing, type Page, type Pairing, type Schema } from './lib/client';
import { applyDelta, endpoint, mergeMessage, topic, type Message, type Tab } from './lib/conversations';
import { StreamClient, type StreamEvent } from './lib/stream';

export default function App() {
  const [pairing, setPairing] = useState<Pairing | null>(null);
  const [starting, setStarting] = useState(true);
  const [wizard, setWizard] = useState(true);
  const [preferred, setPreferred] = useState('');
  const [dark, setDark] = useState(() => localStorage.getItem('legos.theme') === 'dark');
  const [error, setError] = useState('');

  useEffect(() => {
    let alive = true;
    let stored: Pairing | null = null;
    loadPairing().then(async (credentials) => {
      if (!credentials || !alive) return;
      stored = credentials;
      const api = new Client(credentials.origin, credentials.token);
      const { data } = await api.request<Page<Schema['Agent']>>('/agents');
      if (!alive) return;
      setPairing(credentials);
      setWizard(!data.items?.some((agent) => agent.ready));
    }).catch(async (reason) => {
      if (!alive) return;
      if (reason instanceof ApiError && reason.status === 401) await clearPairing();
      else if (stored) { setPairing(stored); setWizard(false); }
      setError(errorText(reason));
    }).finally(() => { if (alive) setStarting(false); });
    return () => { alive = false; };
  }, []);

  useEffect(() => {
    document.documentElement.classList.toggle('dark', dark);
    localStorage.setItem('legos.theme', dark ? 'dark' : 'light');
  }, [dark]);

  if (starting) return <main className="startup" role="status">Connecting to Legos</main>;
  if (wizard || !pairing) return <>
    {error && <p className="startup-error" role="alert">{error}</p>}
    <Onboarding initial={pairing} onFinish={(value, agent) => { setPairing(value); setPreferred(agent || ''); setWizard(false); }} />
  </>;
  return <Workbench pairing={pairing} preferred={preferred} dark={dark} toggleTheme={() => setDark(!dark)}
    disconnect={async () => { await clearPairing(); setPairing(null); setWizard(true); }} />;
}

type WorkbenchProps = { pairing: Pairing; preferred: string; dark: boolean; toggleTheme: () => void; disconnect: () => Promise<void> };
type Modal = { kind: 'space' } | { kind: 'session'; spaceId: string } | null;

function Workbench({ pairing, preferred, dark, toggleTheme, disconnect }: WorkbenchProps) {
  const api = useMemo(() => new Client(pairing.origin, pairing.token), [pairing]);
  const [trees, setTrees] = useState<Tree[]>([]);
  const [agents, setAgents] = useState<Schema['Agent'][]>([]);
  const [engines, setEngines] = useState<Schema['Engine'][]>([]);
  const [permissions, setPermissions] = useState<Schema['PermissionRequest'][]>([]);
  const [messages, setMessages] = useState<Message[]>([]);
  const [tabs, setTabs] = useState<Tab[]>([]);
  const [active, setActive] = useState('');
  const [connection, setConnection] = useState('connecting');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [left, setLeft] = useState(true);
  const [right, setRight] = useState(() => window.innerWidth >= 1280);
  const [account, setAccount] = useState(false);
  const [width, setWidth] = useState<number | undefined>(() => Number(localStorage.getItem('legos.sidebar')) || undefined);
  const [inspectorWidth, setInspectorWidth] = useState<number | undefined>(() => Number(localStorage.getItem('legos.inspector')) || undefined);
  const [modal, setModal] = useState<Modal>(null);
  const [back, setBack] = useState<string[]>([]);
  const [forward, setForward] = useState<string[]>([]);
  const tab = tabs.find((item) => item.key === active);
  const tabRef = useRef<Tab | undefined>(tab);
  tabRef.current = tab;

  const loadWorkspace = useCallback(async () => {
    const [spaceSnapshot, agentSnapshot, engineSnapshot] = await Promise.all([
      api.request<Page<Schema['Space']>>('/spaces'), api.request<Page<Schema['Agent']>>('/agents'),
      api.request<Page<Schema['Engine']>>('/engines'),
    ]);
    const trees = await Promise.all((spaceSnapshot.data.items || []).filter((space) => space.id).map(async (space) =>
      (await api.request<Tree>(`/spaces/${space.id}/tree`)).data));
    setTrees(trees);
    setAgents(agentSnapshot.data.items || []);
    setEngines(engineSnapshot.data.items || []);
    return { seq: Math.min(spaceSnapshot.seq, agentSnapshot.seq), agents: agentSnapshot.data.items || [] };
  }, [api]);

  useEffect(() => {
    let alive = true;
    loadWorkspace().then(({ agents }) => {
      if (!alive || tabRef.current) return;
      const first = agents.find((agent) => agent.id === preferred) || agents[0];
      const direct = first && agentTab(first);
      if (direct) { setTabs([direct]); setActive(direct.key); }
    }).catch((error) => { if (alive) setError(errorText(error)); });
    return () => { alive = false; };
  }, [loadWorkspace, preferred]);

  useEffect(() => {
    const shortcut = (event: KeyboardEvent) => {
      if (!event.metaKey && !event.ctrlKey) return;
      if (event.key.toLowerCase() === 'b') { event.preventDefault(); setLeft((value) => !value); }
      if (event.key.toLowerCase() === 'i') { event.preventDefault(); setRight((value) => !value); }
    };
    window.addEventListener('keydown', shortcut);
    return () => window.removeEventListener('keydown', shortcut);
  }, []);

  const channel = tab && topic(tab);
  const path = tab && endpoint(tab);
  useEffect(() => {
    let alive = true;
    let stream: StreamClient | undefined;
    let permissionFloor = 0;
    let messageFloor = 0;
    let workspaceFloor = 0;
    setMessages([]);
    setBusy(false);
    const reload = async () => {
      const [needs, current, workspace] = await Promise.all([
        api.request<Page<Schema['PermissionRequest']>>('/permissions?state=all'),
        path ? api.request<Page<Message>>(`${path}?limit=200&latest=true`) : undefined,
        loadWorkspace(),
      ]);
      if (!alive) return 0;
      setPermissions(needs.data.items || []);
      setMessages(current?.data.items || []);
      setBusy(current?.data.items?.some((message) => message.state === 'streaming') || false);
      permissionFloor = needs.seq;
      messageFloor = current?.seq ?? needs.seq;
      workspaceFloor = workspace.seq;
      return Math.min(permissionFloor, messageFloor, workspaceFloor);
    };
    function event(frame: StreamEvent) {
      if (frame.topic === 'needs' && frame.seq > permissionFloor) {
        if (frame.type === 'permission.requested') {
          const next = frame.data as Schema['PermissionRequest'];
          setPermissions((items) => [...items.filter((value) => value.id !== next.id), next]);
        }
        if (frame.type === 'permission.resolved') {
          const update = frame.data as { permission_id: string; outcome: Schema['PermissionRequest']['outcome']; option_id: string; by: string };
          setPermissions((items) => items.map((item) => item.id === update.permission_id ?
            { ...item, state: 'resolved', outcome: update.outcome, selected_option_id: update.option_id, answered_by: update.by } : item));
        }
      }
      if (frame.topic === channel && frame.seq > messageFloor) {
        if (frame.type === 'message.created' || frame.type === 'message.completed') {
          const message = frame.data as Message;
          setMessages((items) => mergeMessage(items, message));
          if (message.state === 'streaming') setBusy(true);
        }
        if (frame.type === 'message.delta') setMessages((items) => applyDelta(items, frame.data as Parameters<typeof applyDelta>[1]));
        if (frame.type === 'session.typing') setBusy(Boolean((frame.data as { on: boolean }).on));
      }
      if (frame.seq > workspaceFloor && /^(agent|space|session|source)\.(created|updated|archived|deleted|attached|detached)$/.test(frame.type)) {
        void loadWorkspace().catch((error) => { if (alive) setError(errorText(error)); });
      }
    }
    const topics = ['node', 'needs', ...(channel ? [channel] : [])];
    reload().then((seq) => {
      if (!alive) return;
      stream = new StreamClient(api, topics, seq, event, setConnection, reload);
      void stream.connect();
    }).catch((error) => { if (alive) { setError(errorText(error)); setConnection('offline'); } });
    return () => { alive = false; stream?.close(); };
  }, [api, channel, path, loadWorkspace]);

  function open(next: Tab | null) {
    if (!next || next.key === active) return;
    setTabs((items) => items.some((item) => item.key === next.key) ? items : [...items, next]);
    if (active) setBack((items) => [...items, active]);
    setForward([]);
    setActive(next.key);
  }

  function navigate(direction: 'back' | 'forward') {
    const [stack, setStack, setOther] = direction === 'back' ? [back, setBack, setForward] as const : [forward, setForward, setBack] as const;
    const available = stack.filter((key) => tabs.some((item) => item.key === key));
    const target = available.pop();
    setStack(available);
    if (!target) return;
    if (active) setOther((items) => [...items, active]);
    setActive(target);
  }

  function close(key: string) {
    const next = tabs.filter((item) => item.key !== key);
    setTabs(next);
    if (key === active) setActive(next.at(-1)?.key || '');
  }

  async function send(text: string, key: string, files: NonNullable<Schema['ChatInput']['attachments']>) {
    if (!tab) return false;
    setError('');
    const current = tab.key;
    try {
      const { data } = await api.request<{ message: Message }>(endpoint(tab), 'POST', { text, ...(files.length ? { attachments: files } : {}) }, { 'Idempotency-Key': key });
      if (tabRef.current?.key === current) {
        setMessages((items) => items.some((item) => item.id === data.message.id) ? items : mergeMessage(items, data.message));
      }
      return true;
    } catch (error) { setError(errorText(error)); return false; }
  }

  async function answer(id: string, option: string, remember?: boolean) {
    try {
      const { data } = await api.request<Schema['PermissionRequest']>(`/permissions/${id}/answer`, 'POST', { option_id: option, remember });
      setPermissions((items) => items.map((item) => item.id === id ? data : item));
      setError('');
    } catch (error) { setError(errorText(error)); }
  }

  const needs = permissions.filter((item) => item.state === 'pending');
  const needsSessions = new Set(needs.flatMap((item) => item.session_id ? [item.session_id] : []));
  const defaultWidth = (token: string) => Number.parseFloat(getComputedStyle(document.documentElement).getPropertyValue(token));
  const sessions = trees.flatMap((tree) => [
    ...(tree.loose_sessions || []),
    ...(tree.repos || []).flatMap((repo) => (repo.worktrees || []).flatMap((worktree) => worktree.sessions || [])),
  ]);
  const tabLabel = (item: Tab) => item.kind === 'session' ? sessions.find((session) => session.id === item.id)?.title || item.label : item.label;
  const lead = agents.find((agent) => agent.id === tab?.agentId);
  const engine = engines.find((engine) => engine.id === lead?.engine_id);
  const repo = tab?.kind === 'session' ? trees.flatMap((tree) => tree.repos || [])
    .find((repo) => repo.worktrees?.some((worktree) => worktree.sessions?.some((session) => session.id === tab.id))) : undefined;
  const branch = repo?.worktrees?.find((worktree) => worktree.sessions?.some((session) => session.id === tab?.id))?.branch;

  return <main className="studio-frame">
    <div className="workbench">
      <div className="workbench-body">
        <NavRail needsCount={needs.length} accountOpen={account} onToggleAccount={() => setAccount(!account)} />
        {account && <div className="account-menu" onKeyDown={(event) => { if (event.key === 'Escape') setAccount(false); }}>
          <button className="account-action" type="button" onClick={() => { toggleTheme(); setAccount(false); }}>
            {dark ? <Sun size={15} aria-hidden /> : <Moon size={15} aria-hidden />}
            {dark ? 'Light theme' : 'Dark theme'}
          </button>
          <button className="account-action" type="button" onClick={() => void disconnect().catch((error) => setError(errorText(error)))}>
            Forget paired node
          </button>
        </div>}
        <div className="workbench-main">
          <WorkbenchBar agents={agents} tabs={tabs} active={active} sidebarOpen={left} inspectorOpen={right}
            needsCount={needs.length} needsSessions={needsSessions} sidebarWidth={width} inspectorWidth={inspectorWidth}
            canBack={back.some((key) => tabs.some((item) => item.key === key))}
            canForward={forward.some((key) => tabs.some((item) => item.key === key))}
            label={tabLabel} onToggleSidebar={() => setLeft(!left)} onToggleInspector={() => setRight(!right)}
            onNavigate={navigate} onOpen={open} onClose={close} />
          <div className="workbench-body">
            {left && <>
              <WorkspaceSidebar trees={trees} agents={agents} active={active} width={width} needs={needsSessions}
                onOpen={open} onNew={(spaceId) => setModal({ kind: 'session', spaceId })} onSpace={() => setModal({ kind: 'space' })} />
              <ResizeHandle orientation="vertical" value={width || defaultWidth('--sidebar-width')} min={180} max={360}
                defaultValue={defaultWidth('--sidebar-width')} label="Resize sidebar"
                onChange={(value) => { setWidth(value); localStorage.setItem('legos.sidebar', String(value)); }} />
            </>}
            <div className="conversation">
              {error && <div role="alert" className="error-banner"><span>{error}</span><button aria-label="Dismiss error" className="icon-button" onClick={() => setError('')}><X size={15} /></button></div>}
              {tab ? <ChatThread key={tab.key} label={tab.kind === 'agent' ? 'Home Chat' : tabLabel(tab)}
                kind={tab.kind} lead={lead} repo={repo?.source?.name} branch={branch || undefined}
                messages={messages} agents={agents} permissions={permissions} busy={busy} onSend={send} onAnswer={answer}
                engineControl={tab.kind !== 'goals' && <ModelPicker key={tab.key} api={api}
                  path={tab.kind === 'agent' ? `/agents/${tab.id}/chat/model` : `/sessions/${tab.id}/model`}
                  engineName={engine?.name || 'Model'} busy={busy} />}
                onStop={() => void api.request(`/sessions/${tab.id}/stop`, 'POST').catch((error) => setError(errorText(error)))} />
                : <div className="startup">Open a conversation from the workspace tree.</div>}
            </div>
            {right && <>
              <ResizeHandle orientation="vertical" value={inspectorWidth || defaultWidth('--inspector-width')} min={220} max={420}
                defaultValue={defaultWidth('--inspector-width')} label="Resize inspector" invert
                onChange={(value) => { setInspectorWidth(value); localStorage.setItem('legos.inspector', String(value)); }} />
              <aside className="inspector" style={{ width: inspectorWidth }} aria-label="Workspace inspector">
                <header className="inspector-header">
                  <h2>Needs you &amp; goals</h2>
                  {needs.length > 0 && <span className="text-[var(--warn)]">{needs.length} need you</span>}
                </header>
                <div className="inspector-content">
                  {needs.length ? <>
                    <div className="inspector-section-heading"><h3>Needs you</h3><span>{needs.length}</span></div>
                    {needs.map((item) => {
                      const session = sessions.find((session) => session.id === item.session_id);
                      const command = item.tool_call?.title;
                      return <details className="inspector-approval" key={item.id}>
                        <summary>
                          <CircleAlert size={14} aria-hidden />
                          <span>
                            <strong>{session?.title || 'Permission requested'}</strong>
                            {typeof command === 'string' && <small>{command}</small>}
                          </span>
                        </summary>
                        <PermissionCard value={item} onAnswer={answer} />
                      </details>;
                    })}
                  </> : <p>Nothing needs you right now.</p>}
                </div>
              </aside>
            </>}
          </div>
        </div>
      </div>
      <footer className="status-bar" aria-label="Status bar">
        <span className="flex items-center gap-2"><span aria-hidden className="status-dot" data-connected={connection === 'connected'} />
          {new URL(pairing.origin).hostname === '127.0.0.1' ? 'Local' : new URL(pairing.origin).hostname}
          {connection !== 'connected' && ` · ${connection}`}</span>
        {needs.length > 0 && <button className="icon-button ml-auto status-needs" type="button" onClick={() => setRight(true)}
          aria-label={`${needs.length} pending permissions`}><CircleAlert size={14} aria-hidden /> {needs.length} need you</button>}
      </footer>
    </div>
    {modal && <CreateDialog key={modal.kind} modal={modal} trees={trees} api={api} onClose={() => setModal(null)} onCreate={(tab) => { open(tab); void loadWorkspace(); }} />}
  </main>;
}

function CreateDialog({ modal, trees, api, onClose, onCreate }: {
  modal: NonNullable<Modal>; trees: Tree[]; api: Client; onClose: () => void; onCreate: (tab: Tab | null) => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [name, setName] = useState('');
  const [space, setSpace] = useState(modal.kind === 'session' ? modal.spaceId : '');
  const [error, setError] = useState('');
  const [saving, setSaving] = useState(false);
  const [source, setSource] = useState('');
  const [mode, setMode] = useState('branch');
  const [branch, setBranch] = useState('');
  const [branches, setBranches] = useState<{ name: string; current: boolean }[]>([]);
  const repos = trees.find((tree) => tree.space?.id === space)?.repos || [];
  useEffect(() => { dialog.current?.showModal(); }, []);
  useEffect(() => {
    if (!source) return;
    let alive = true;
    api.request<{ items: { name: string; current: boolean }[] }>(`/sources/${source}/branches`).then(({ data }) => {
      if (!alive) return;
      setBranches(data.items);
      setBranch(data.items.find((item) => item.current)?.name || data.items[0]?.name || '');
    }).catch((error) => { if (alive) setError(errorText(error)); });
    return () => { alive = false; };
  }, [api, source]);

  async function submit(event: React.FormEvent) {
    event.preventDefault();
    setSaving(true);
    try {
      if (modal.kind === 'space') {
        await api.request('/spaces', 'POST', { name: name.trim() });
        onCreate(null);
      } else {
        const { data } = await api.request<Schema['Session']>(`/spaces/${space}/sessions`, 'POST', {
          title: name.trim(), mode: source ? mode : 'none', source_id: source || undefined,
          branch: source && mode === 'checkout' ? branch : undefined, from_branch: source && mode === 'branch' ? branch : undefined,
        });
        onCreate(sessionTab(data));
      }
      onClose();
    } catch (error) { setError(errorText(error)); }
    finally { setSaving(false); }
  }

  return <dialog ref={dialog} onCancel={onClose} aria-labelledby="create-heading">
    <form onSubmit={submit}>
      <h2 id="create-heading">{modal.kind === 'space' ? 'Add space' : 'New session'}</h2>
      <label>{modal.kind === 'space' ? 'Space name' : 'Session title'}<input value={name} maxLength={modal.kind === 'space' ? 64 : 120} onChange={(event) => setName(event.target.value)} required={modal.kind === 'space'} /></label>
      {modal.kind === 'session' && <>
        <label>Space<select value={space} onChange={(event) => { setSpace(event.target.value); setSource(''); }} required>
          {trees.map(({ space }) => <option value={space?.id} key={space?.id}>{space?.name}</option>)}
        </select></label>
        {repos.length > 0 && <label>Repository<select value={source} onChange={(event) => { setSource(event.target.value); setBranches([]); setBranch(''); }}>
          <option value="">No repository</option>
          {repos.map(({ source }) => <option value={source?.id} key={source?.id}>{source?.name}</option>)}
        </select></label>}
        {source && <>
          <label>Checkout<select value={mode} onChange={(event) => { setMode(event.target.value); setBranch(branches.find((branch) => branch.current)?.name || ''); }}>
            <option value="branch">New worktree</option><option value="checkout">Active checkout</option>
          </select></label>
          <label>Branch<select value={branch} onChange={(event) => setBranch(event.target.value)} required>
            {branches.filter((branch) => mode === 'branch' || branch.current).map(({ name }) => <option value={name} key={name}>{name}</option>)}
          </select></label>
        </>}
      </>}
      {error && <p role="alert" className="form-error">{error}</p>}
      <div className="flex justify-end gap-2"><button type="button" className="secondary-button" onClick={onClose}>Cancel</button>
        <button type="submit" className="primary-button" disabled={saving}>{modal.kind === 'space' ? 'Add space' : 'Create session'}</button></div>
    </form>
  </dialog>;
}


function ModelPicker({ api, path, busy, engineName }: { api: Client; path: string; busy: boolean; engineName: string }) {
  const [models, setModels] = useState<Schema['ChatModels']>();
  const [error, setError] = useState('');
  const [loading, setLoading] = useState(false);

  async function request(id?: string) {
    setLoading(true);
    setError('');
    try {
      const { data } = await api.request<Schema['ChatModels']>(path, id ? 'POST' : 'GET', id ? { model_id: id } : undefined);
      setModels(data);
    } catch (error) { setError(errorText(error)); }
    finally { setLoading(false); }
  }

  return <details className="model-picker" onToggle={(event) => {
    if (event.currentTarget.open && !busy && !models && !loading) void request();
  }}>
    <summary>{models?.items?.find((model) => model.id === models.current_model_id)?.name || engineName}</summary>
    <div>
      {busy ? <p>Wait for the current turn to finish.</p> : loading ? <p role="status">Loading models</p> : error ? <>
        <p role="alert" className="form-error">{error}</p><button type="button" className="secondary-button" onClick={() => void request()}>Retry</button>
      </> : models?.items?.length ? <label>Engine model<select value={models.current_model_id || ''} onChange={(event) => void request(event.target.value)}>
        {models.items.map((model) => <option key={model.id} value={model.id}>{model.name}</option>)}
      </select></label> : <p>No models advertised by this engine.</p>}
    </div>
  </details>;
}
