import { useLayoutEffect, useRef, useState } from 'react';
import type { AgentSettingsTarget } from '../agents/AgentSettings';
import { type View } from '../app/NavRail';
import { type SettingsTab } from './SettingsView';
import { type Schema } from '../../lib/client';

type Deps = {
  agents: Schema['Agent'][];
  view: Exclude<View, 'settings'>;
  setView: (view: Exclude<View, 'settings'>) => void;
  phone: boolean;
  setActivity: (open: boolean) => void;
  setLeft: (open: boolean) => void;
  setProfile: (profile: undefined) => void;
};

export function useSettingsNav({ agents, view, setView, phone, setActivity, setLeft, setProfile }: Deps) {
  const [settingsTab, setSettingsTab] = useState<SettingsTab>(() => {
    const query = new URLSearchParams(window.location.search);
    if (query.get('view') !== 'settings') return 'general';
    if (query.has('app')) return 'mcp';
    const section = query.get('section');
    return section === 'mcp' || section === 'skills' ? section : 'general';
  });
  type Resource = Schema['ManagedCapabilityRef'];
  type Panel = { agent: Schema['Agent']; target: AgentSettingsTarget; trigger?: HTMLElement; resource?: Resource };
  const [settingsEntry, setSettingsEntry] = useState<{
    openCatalog?: boolean; initialServerId?: string; returnToOrganization?: boolean;
    initialSkillSlug?: string; initialAgentId?: string; caller?: Panel;
  } | undefined>(() => {
    const query = new URLSearchParams(window.location.search);
    if (query.get('view') !== 'settings') return undefined;
    const app = query.get('app');
    return app === 'add' ? { openCatalog: true } : { initialServerId: app || undefined };
  });
  const settingsTrigger = useRef<HTMLElement | null>(null);
  const [organizationCaller, setOrganizationCaller] = useState<{ view: typeof view; trigger: HTMLElement | null }>();
  const settingsOpen = Boolean(settingsEntry);

  function viewOrganization() {
    const trigger = settingsTrigger.current;
    navigateRail('agents');
    setOrganizationCaller({ view, trigger });
  }

  function backToSettings() {
    if (!organizationCaller) return;
    setView(organizationCaller.view);
    setOrganizationCaller(undefined);
    settingsTrigger.current = organizationCaller.trigger;
    setSettingsTab('general');
    setSettingsEntry({ returnToOrganization: true });
  }

  useLayoutEffect(() => {
    if (settingsOpen || !settingsTrigger.current) return;
    settingsTrigger.current.focus({ preventScroll: true });
    settingsTrigger.current = null;
  }, [settingsOpen]);

  function openSettings(tab: SettingsTab, trigger?: HTMLElement, openCatalog = false) {
    if (settingsOpen) return;
    settingsTrigger.current = trigger ?? (document.activeElement instanceof HTMLElement ? document.activeElement : null);
    setSettingsTab(tab);
    setSettingsEntry({ openCatalog });
  }

  function navigateRail(next: View, trigger?: HTMLButtonElement) {
    if (next === 'settings') {
      openSettings(settingsTab, trigger);
      return;
    }
    settingsTrigger.current = null;
    setOrganizationCaller(undefined);
    setSettingsEntry(undefined);
    setProfile(undefined);
    if (!phone) {
      setActivity(false);
      if (next === 'sessions') setLeft(true);
    }
    setView(next);
  }
  const [panel, setPanel] = useState<Panel>();
  const [addingApp, setAddingApp] = useState(false);
  const panelAgent = panel && (agents.find(item => item.id === panel.agent.id) ?? panel.agent);

  function manageResource(resource: Resource) {
    if (!panel) return;
    closePanel();
    if (settingsOpen && panel.resource?.id === resource.id && panel.resource.kind === resource.kind) return;
    setSettingsTab(resource.kind === 'server' ? 'mcp' : 'skills');
    setSettingsEntry({
      initialServerId: resource.kind === 'server' ? resource.id : undefined,
      initialSkillSlug: resource.kind === 'skill' ? resource.id : undefined,
      initialAgentId: panel.agent.id,
      caller: settingsOpen ? settingsEntry?.caller : { ...panel, target: 'tools', resource },
    });
  }

  const panelTrigger = useRef<HTMLElement | undefined>(undefined);
  useLayoutEffect(() => {
    if (panel) panelTrigger.current = panel.trigger;
    else {
      panelTrigger.current?.focus({ preventScroll: true });
      panelTrigger.current = undefined;
    }
  }, [panel]);

  function closePanel() {
    setPanel(undefined);
  }
  return {
    settingsTab, setSettingsTab, settingsEntry, setSettingsEntry, settingsTrigger, organizationCaller, setOrganizationCaller, settingsOpen,
    viewOrganization, backToSettings, openSettings, navigateRail, panel, setPanel, addingApp, setAddingApp, panelAgent, manageResource, closePanel,
  };
}
