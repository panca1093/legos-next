import { ArrowLeft, ArrowRight, Brain, FolderTree, History, Inbox, PanelLeft, PanelRight, Plus, SquareTerminal, Target, X } from 'lucide-react';
import { useState } from 'react';
import { Icon, IconButton } from 'virtual:legos-design-system';
import type { Schema } from '../lib/client';
import { agentDisplayName, isConversationTab, isCustomAgent, type Tab } from '../lib/conversations';
import { AgentIcon } from './AgentIcon';
import { agentTab } from './WorkspaceSidebar';

export type InspectorTab = 'now' | 'explorer' | 'memory' | 'history';

type Props = {
  agents: Schema['Agent'][];
  engines: Schema['Engine'][];
  tabs: Tab[];
  active: string;
  needsCount: number;
  needsSessions: ReadonlySet<string>;
  sidebarOpen: boolean;
  inspectorOpen: boolean;
  sidebarWidth?: number;
  inspectorWidth?: number;
  inspectorTab: InspectorTab;
  agentInspector?: (node: HTMLDivElement | null) => void;
  canBack: boolean;
  canForward: boolean;
  label: (tab: Tab) => string;
  onInspectorTab: (tab: InspectorTab) => void;
  onToggleSidebar: () => void;
  onToggleInspector: () => void;
  onNavigate: (direction: 'back' | 'forward') => void;
  onOpen: (tab: Tab | null) => void;
  onClose: (key: string) => void;
};

const sections: { label: string; icon: typeof Inbox; tab?: InspectorTab }[] = [
  { label: 'Needs you & goals', icon: Inbox, tab: 'now' },
  { label: 'Explorer', icon: FolderTree, tab: 'explorer' },
  { label: 'Goal & signals', icon: Target },
  { label: 'Space memory', icon: Brain, tab: 'memory' },
  { label: 'Session history', icon: History, tab: 'history' },
];

export function WorkbenchBar({
  agents, engines, tabs, active, needsCount, needsSessions, sidebarOpen, inspectorOpen,
  sidebarWidth, inspectorWidth, inspectorTab, agentInspector, canBack, canForward, label, onInspectorTab, onToggleSidebar,
  onToggleInspector, onNavigate, onOpen, onClose,
}: Props) {
  const [picker, setPicker] = useState(false);
  const seenEngines = new Set<string>();
  const pickable = agents.filter((agent) => isCustomAgent(agent) || (!seenEngines.has(agent.implicit_engine!) && seenEngines.add(agent.implicit_engine!)));

  return (
    <header className="workbench-header" data-tauri-drag-region aria-label="Workbench bar">
      <div className={`header-cluster sidebar-cluster ${sidebarOpen ? 'is-open' : ''}`}
        style={sidebarOpen ? { width: sidebarWidth } : undefined}>
        <div className="flex items-center gap-2">
          <span className="phone-hide text-body font-semibold tracking-tight">Legos</span>
          <button type="button" className="icon-button panel-toggle" aria-label="Toggle sidebar"
            aria-expanded={sidebarOpen} title="Toggle sidebar (⌘B)" onClick={onToggleSidebar}>
            <PanelLeft size={14} aria-hidden />
          </button>
        </div>
        <div className="phone-hide flex items-center">
          <button type="button" className="icon-button" aria-label="Previous tab" disabled={!canBack}
            onClick={() => onNavigate('back')}><ArrowLeft size={14} aria-hidden /></button>
          <button type="button" className="icon-button" aria-label="Next tab" disabled={!canForward}
            onClick={() => onNavigate('forward')}><ArrowRight size={14} aria-hidden /></button>
        </div>
      </div>
      <div className="tabs" data-tauri-drag-region role="tablist" aria-label="Open conversations">
        {tabs.map((tab) => {
          const selected = tab.key === active;
          const agent = isConversationTab(tab) && agents.find((item) => item.id === tab.agentId);
          return (
            <div className="tab" data-active={selected} key={tab.key}>
              <button type="button" className="tab-label" role="tab" aria-selected={selected} title={label(tab)}
                onClick={() => { onOpen(tab); setPicker(false); }}>
                {agent ? <AgentIcon agent={agent} size="xs" showTooltip={false} /> : tab.kind === 'file' || tab.kind === 'identity' ? <Icon name="file" size={14} className="text-[var(--accent)]" />
                  : tab.kind === 'diff' ? <Icon name="branch" size={14} className="text-[var(--accent)]" />
                    : tab.kind === 'terminal' ? <SquareTerminal size={14} className="text-[var(--accent)]" aria-hidden />
                      : <Plus size={14} className="text-[var(--accent)]" aria-hidden />}
                <span className="truncate">{label(tab)}</span>
                {needsSessions.has(tab.id) && <span className="tab-alert" aria-label="Needs you" />}
              </button>
              <button type="button" className="tab-close" aria-label={`Close ${label(tab)}`}
                onClick={() => onClose(tab.key)}><X size={13} aria-hidden /></button>
            </div>
          );
        })}
        <button type="button" className="icon-button" aria-label="New agent tab" aria-expanded={picker}
          disabled={!pickable.length} onClick={() => setPicker(!picker)}><Plus size={16} aria-hidden /></button>
      </div>
      <div className={`header-cluster inspector-cluster ${inspectorOpen ? 'is-open' : ''}`}
        style={inspectorOpen ? { width: inspectorWidth } : undefined}>
        {inspectorOpen && agentInspector && <div className="agent-tab-strip min-w-0 flex-1" ref={agentInspector} />}
        {inspectorOpen && !agentInspector && <div className="flex items-center gap-1" aria-label="Inspector sections">
          {sections.map(({ label, icon: Icon, tab }) => tab === 'explorer'
            ? <IconButton key={tab} icon="folder" label={label} pressed={inspectorTab === tab}
                onClick={() => onInspectorTab(tab)} />
            : (
            <button key={label} type="button" className="icon-button inspector-section"
              aria-label={label} title={label} disabled={!tab} aria-pressed={tab === inspectorTab}
              onClick={() => tab && onInspectorTab(tab)}>
              <Icon size={14} aria-hidden />
              {tab === 'now' && needsCount > 0 && <span className="tab-alert" aria-hidden />}
            </button>
          ))}
        </div>}
        <button type="button" className="icon-button panel-toggle" aria-label="Toggle inspector"
          aria-expanded={inspectorOpen} title="Toggle inspector (⌘I)" onClick={onToggleInspector}>
          <PanelRight size={14} aria-hidden />
        </button>
      </div>
      {picker && <div className="agent-picker" aria-label="Open a conversation" onKeyDown={(event) => {
        if (event.key === 'Escape') setPicker(false);
      }}>
        {pickable.map((agent) => (
          <button key={agent.id} type="button" className="agent-picker-row" onClick={() => {
            onOpen(agentTab(agent));
            setPicker(false);
          }}>
            <AgentIcon agent={agent} />
            <span>{agentDisplayName(agent, engines)}<small>{agent.role}</small></span>
          </button>
        ))}
      </div>}
    </header>
  );
}
