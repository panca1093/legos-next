import { ArrowLeft, ArrowRight, Brain, FolderTree, History, ListTodo, MessageSquare, MessagesSquare, PanelLeft, PanelRight, Plus, SquareTerminal, X } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import './shell.css';
import { Icon } from 'virtual:legos-design-system';
import type { Schema } from '../../lib/client';
import { agentDisplayName, isCustomAgent, type Tab } from '../../lib/conversations';
import { AgentIcon } from '../agents/AgentIcon';
import type { AgentFileTab } from '../agents/AgentFiles';
import { agentTab } from './WorkspaceSidebar';

export type InspectorTab = 'now' | 'explorer' | 'memory' | 'history';

type Props = {
  agents: Schema['Agent'][];
  engines: Schema['Engine'][];
  tabs: (Tab | AgentFileTab)[];
  active: string;
  needsSessions: ReadonlySet<string>;
  sidebarOpen: boolean;
  inspectorOpen: boolean;
  sidebarWidth?: number;
  inspectorWidth?: number;
  inspectorTab: InspectorTab;
  agentInspector?: (node: HTMLDivElement | null) => void;
  canBack: boolean;
  canForward: boolean;
  label: (tab: Tab | AgentFileTab) => string;
  onInspectorTab: (tab: InspectorTab) => void;
  onToggleSidebar: () => void;
  onToggleInspector: () => void;
  onNavigate: (direction: 'back' | 'forward') => void;
  onOpen: (tab: Tab | AgentFileTab | null) => void;
  onClose: (key: string) => void;
  onNewSession?: () => void;
  onTerminal?: () => void;
  sidebarTitle?: string;
};

const sections: { label: string; icon: typeof FolderTree; tab: InspectorTab }[] = [
  { label: 'Explorer', icon: FolderTree, tab: 'explorer' },
  { label: 'Space memory', icon: Brain, tab: 'memory' },
  { label: 'Session history', icon: History, tab: 'history' },
];

export function WorkbenchBar({
  agents, engines, tabs, active, needsSessions, sidebarOpen, inspectorOpen,
  sidebarWidth, inspectorWidth, inspectorTab, agentInspector, canBack, canForward, label, onInspectorTab, onToggleSidebar,
  onToggleInspector, onNavigate, onOpen, onClose, onNewSession, onTerminal, sidebarTitle = 'Legos Studio',
}: Props) {
  const [picker, setPicker] = useState(false);
  const pickerRoot = useRef<HTMLDivElement>(null);
  const pickerButton = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (!picker) return;
    pickerRoot.current?.querySelector<HTMLButtonElement>('.agent-picker button:not(:disabled)')?.focus();
    function dismiss(event: PointerEvent) {
      if (!pickerRoot.current?.contains(event.target as Node)) setPicker(false);
    }
    document.addEventListener('pointerdown', dismiss);
    return () => document.removeEventListener('pointerdown', dismiss);
  }, [picker]);
  function selectNewTab(action: () => void) {
    setPicker(false);
    action();
  }
  const seenEngines = new Set<string>();
  const pickable = agents.filter((agent) => isCustomAgent(agent) || (!seenEngines.has(agent.implicit_engine!) && seenEngines.add(agent.implicit_engine!)));

  return (
    <header className="workbench-header studio-tab-dock" data-tauri-drag-region aria-label="Workbench bar">
      <div className={`header-cluster sidebar-cluster ${sidebarOpen ? 'is-open' : ''}`}
        style={sidebarOpen ? { width: sidebarWidth } : undefined}>
        <div className="flex items-center gap-2">
          {sidebarOpen && <span className="phone-hide text-body font-semibold tracking-tight truncate">{sidebarTitle}</span>}
          <button type="button" className="icon-button panel-toggle" aria-label="Toggle sidebar"
            aria-expanded={sidebarOpen} title="Toggle sidebar (⌘B)" onClick={onToggleSidebar}>
            <PanelLeft size={14} aria-hidden />
          </button>
        </div>
        <div className="studio-tab-arrows phone-hide flex items-center">
          <button type="button" className="icon-button" aria-label="Previous tab" disabled={!canBack}
            onClick={() => onNavigate('back')}><ArrowLeft size={14} aria-hidden /></button>
          <button type="button" className="icon-button" aria-label="Next tab" disabled={!canForward}
            onClick={() => onNavigate('forward')}><ArrowRight size={14} aria-hidden /></button>
        </div>
      </div>
      <div className="tabs" data-tauri-drag-region role="tablist" aria-label="Open conversations">
        {tabs.map((tab) => {
          const selected = tab.key === active;
          const agent = tab.kind === 'agent' && agents.find((item) => item.id === tab.agentId);
          return (
            <div className="tab" data-active={selected} key={tab.key}>
              <button type="button" className="tab-label" role="tab" aria-selected={selected} title={label(tab)}
                onClick={() => { onOpen(tab); setPicker(false); }}
                onKeyDown={(event) => {
                  const direction = event.key === 'ArrowLeft' ? -1 : event.key === 'ArrowRight' ? 1 : 0;
                  if (!direction) return;
                  event.preventDefault();
                  const next = (tabs.indexOf(tab) + direction + tabs.length) % tabs.length;
                  onOpen(tabs[next]);
                  event.currentTarget.closest('[role="tablist"]')?.querySelectorAll<HTMLButtonElement>('[role="tab"]')[next]?.focus();
                }}>
                {tab.kind === 'session' ? <MessagesSquare size={13} aria-hidden /> : agent ? <AgentIcon agent={agent} size="xs" showTooltip={false} /> : tab.kind === 'file' || tab.kind === 'agentfile' ? <Icon name="file" size={14} className="text-[var(--accent)]" />
                  : tab.kind === 'diff' ? <Icon name="branch" size={14} className="text-[var(--accent)]" />
                    : tab.kind === 'terminal' ? <SquareTerminal size={14} className="text-[var(--accent)]" aria-hidden />
                      : tab.kind === 'task' ? <ListTodo size={14} className="text-[var(--accent)]" aria-hidden />
                      : <Plus size={14} className="text-[var(--accent)]" aria-hidden />}
                <span className="truncate">{label(tab)}</span>
                {tab.kind !== 'agentfile' && needsSessions.has(tab.id) && <span className="tab-alert" aria-label="Needs you" />}
              </button>
              <button type="button" className="tab-close" aria-label={`Close ${label(tab)}`}
                onClick={() => onClose(tab.key)}><X size={12} aria-hidden /></button>
            </div>
          );
        })}
      </div>
      <div ref={pickerRoot} className="studio-new-tab" onKeyDown={(event) => {
        if (event.key !== 'Escape' || !picker) return;
        event.stopPropagation();
        setPicker(false);
        pickerButton.current?.focus();
      }}>
        <button ref={pickerButton} type="button" className="icon-button studio-new-tab-button" aria-label="New tab"
          title="New tab" aria-expanded={picker} onClick={() => setPicker(!picker)}><Plus size={16} aria-hidden /></button>
        {picker && <div className="agent-picker studio-new-tab-menu" aria-label="Open a tab">
          <button type="button" className="agent-picker-row" disabled={!onNewSession}
            onClick={() => onNewSession && selectNewTab(onNewSession)}>
            <MessageSquare size={15} aria-hidden />New session
          </button>
          <button type="button" className="agent-picker-row" disabled={!onTerminal}
            onClick={() => onTerminal && selectNewTab(onTerminal)}>
            <SquareTerminal size={15} aria-hidden />Terminal session
          </button>
          {pickable.map((agent) => (
            <button key={agent.id} type="button" className="agent-picker-row" onClick={() => selectNewTab(() => onOpen(agentTab(agent)))}>
              <AgentIcon agent={agent} />
              <span>{agentDisplayName(agent, engines)}<small>{agent.role}</small></span>
            </button>
          ))}
        </div>}
      </div>
      <div className={`header-cluster inspector-cluster ${inspectorOpen ? 'is-open' : ''}`}
        style={inspectorOpen ? { width: inspectorWidth } : undefined}>
        {inspectorOpen && agentInspector && <div className="agent-tab-strip min-w-0 flex-1" ref={agentInspector} />}
        {inspectorOpen && !agentInspector && <div className="inspector-sections" role="group" aria-label="Inspector sections">
          {sections.map(({ label, icon: SectionIcon, tab }) => (
            <button key={tab} type="button" className="icon-button inspector-section"
              aria-label={label} title={label} aria-pressed={tab === inspectorTab}
              onClick={() => onInspectorTab(tab)}>
              <SectionIcon size={16} aria-hidden />
            </button>
          ))}
        </div>}
        <button type="button" className="icon-button panel-toggle" aria-label="Toggle inspector"
          aria-expanded={inspectorOpen} title="Toggle inspector (⌘I)" onClick={onToggleInspector}>
          <PanelRight size={14} aria-hidden />
        </button>
      </div>
    </header>
  );
}
