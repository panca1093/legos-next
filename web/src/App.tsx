import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { AppUpdateCard, useAppUpdate } from './components/app/AppUpdate';
import { useServerStop } from './components/app/useServerStop';
import { Onboarding } from './components/onboarding/Onboarding';
import { Workbench } from './components/app/Workbench';
import { isDark, parseTheme, useSystemDark, type Theme } from './lib/theme';
import { activateNode, ApiError, Client, errorText, forgetNode, loadNodes, normalizeNode, removeNode, upsertNode, type NodeStore, type Page, type PairedNode, type Schema } from './lib/client';

function hasSetup(agent: Schema['Agent']) {
  return Boolean(agent.ready || agent.character);
}

export default function App() {
  const [nodeStore, setNodeStore] = useState<NodeStore | null>(null);
  const [starting, setStarting] = useState(true);
  const [wizard, setWizard] = useState(true);
  const [theme, setTheme] = useState<Theme>(() => parseTheme(localStorage.getItem('legos.theme')));
  const dark = isDark(theme, useSystemDark());
  const [error, setError] = useState('');
  const nodeGen = useRef(0);
  const server = useServerStop();
  const update = useAppUpdate(server.stop);

  const activeNode = nodeStore?.nodes.find((node) => node.id === nodeStore.activeId) || null;

  useEffect(() => {
    if (!starting) return;
    let alive = true;
    let stored: NodeStore | null = null;
    loadNodes().then(async (loaded) => {
      if (!loaded || !alive) return;
      stored = loaded;
      const active = loaded.nodes.find((node) => node.id === loaded.activeId) || loaded.nodes[0];
      const api = new Client(active.origin, active.token);
      const { data } = await api.request<Page<Schema['Agent']>>('/agents');
      if (!alive) return;
      let nextStore = loaded;
      if (active.id === active.origin) {
        const info = await api.request<Schema['Node']>('/node').then((res) => res.data).catch(() => undefined);
        if (info?.id && alive) {
          const upgraded = normalizeNode({ ...active, id: info.id, name: info.name, kind: info.kind });
          nextStore = await upsertNode(upgraded);
        }
      }
      if (!alive) return;
      setNodeStore(nextStore);
      setWizard(!data.items?.some(hasSetup));
    }).catch(async (reason) => {
      if (!alive) return;
      if (reason instanceof ApiError && reason.status === 401 && stored) {
        const refused = stored.nodes.find((node) => node.id === stored?.activeId);
        const remaining = await removeNode(stored.activeId, refused?.token);
        if (!alive) return;
        setNodeStore(remaining);
        setWizard(!remaining);
      } else if (stored) {
        setNodeStore(stored);
        setWizard(false);
      }
      setError(errorText(reason));
    }).finally(() => { if (alive) setStarting(false); });
    return () => { alive = false; };
  }, [starting]);

  useLayoutEffect(() => {
    document.documentElement.classList.toggle('dark', dark);
    localStorage.setItem('legos.theme', theme);
  }, [dark, theme]);

  async function switchNode(nodeId: string) {
    if (!nodeStore || nodeStore.activeId === nodeId) return;
    const target = nodeStore.nodes.find((node) => node.id === nodeId);
    if (!target) return;
    const gen = ++nodeGen.current;
    let nextWizard = wizard;
    let nextError = '';
    if (wizard) {
      try {
        const { data } = await new Client(target.origin, target.token).request<Page<Schema['Agent']>>('/agents');
        nextWizard = !data.items?.some(hasSetup);
      } catch (reason) {
        nextWizard = false;
        nextError = errorText(reason);
      }
      if (gen !== nodeGen.current) return;
    }
    const next = await activateNode(nodeId);
    if (gen !== nodeGen.current) return;
    setNodeStore(next);
    setWizard(nextWizard);
    setError(nextError);
  }

  async function addNode(node: PairedNode) {
    const gen = ++nodeGen.current;
    const next = await upsertNode(node);
    if (gen !== nodeGen.current) return;
    setNodeStore(next);
    setWizard(false);
    setError('');
  }

  if (starting) return <main className="startup" role="status">Connecting to Legos</main>;
  if (wizard || !activeNode || !nodeStore) return <>
    {error && <p className="startup-error" role="alert">{error}</p>}
    <Onboarding
      key={activeNode?.id || 'new'}
      dark={dark}
      onToggleDark={() => setTheme(dark ? 'light' : 'dark')}
      initial={activeNode}
      onPaired={() => setStarting(true)}
      nodes={nodeStore?.nodes}
      onSwitchNode={(id) => void switchNode(id)}
      onAddNode={addNode}
      onFinish={async (value) => {
        const gen = ++nodeGen.current;
        const next = await upsertNode(normalizeNode(value));
        if (gen !== nodeGen.current) return;
        setNodeStore(next);
        setWizard(false);
        setError('');
      }}
    />
    <AppUpdateCard u={update} />
    {server.view}
  </>;
  return <>
    <Workbench key={JSON.stringify([activeNode.id, activeNode.deviceId])} node={activeNode} nodes={nodeStore.nodes} dark={dark} theme={theme}
      update={update}
      onTheme={setTheme} onSwitchNode={(id) => void switchNode(id)} onAddNode={addNode}
      disconnect={async () => {
        const gen = ++nodeGen.current;
        const remaining = await forgetNode(activeNode.id);
        if (gen !== nodeGen.current) return;
        setNodeStore(remaining);
        setError('');
        if (!remaining) setWizard(true);
      }} />
    <AppUpdateCard u={update} />
    {server.view}
  </>;
}
