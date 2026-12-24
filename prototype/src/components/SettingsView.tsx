import { BookOpen, ChevronLeft, Plug, Settings2 } from 'lucide-react';
import type { AppUpdate } from './UpdateCard';
import type { AgentProfile, McpServer, PluginSkill, SettingsTab, WorkspaceSettings } from '../types/studio';
import { GeneralSettings } from './GeneralSettings';
import { McpSettings } from './McpSettings';
import { SkillSettings } from './SkillSettings';

export interface SettingsViewProps {
  onBack: () => void;
  initialServerId?: string;
  openCatalog?: boolean;
  onViewAgent?: (agentId: string, serverId: string) => void;
  onOrganization?: () => void;
  update: AppUpdate;
  activeTab: SettingsTab;
  onChangeTab: (tab: SettingsTab) => void;
  settings: WorkspaceSettings;
  onChangeSettings: (next: WorkspaceSettings) => void;
  dark: boolean;
  onToggleDark: () => void;
  mcpServers: McpServer[];
  onAddMcp: (server: McpServer) => void;
  onToggleMcp: (id: string) => void;
  onDeleteMcp: (id: string) => void;
  onUpdateMcpStatus: (id: string, status: McpServer['status'], latencyMs: number) => void;
  onUpdateMcp: (server: McpServer) => void;
  skills: PluginSkill[];
  agents: AgentProfile[];
  onToggleSkill: (id: string) => void;
  onToggleSkillAgent: (skillId: string, agentId: string) => void;
  onAddSkill: (skill: PluginSkill) => void;
}

const sections = [
  { id: 'general', label: 'General', icon: Settings2, component: GeneralSettings },
  { id: 'mcp', label: 'Apps & MCP', icon: Plug, component: McpSettings },
  { id: 'skills', label: 'Skills', icon: BookOpen, component: SkillSettings },
] as const;

export function SettingsView(props: SettingsViewProps) {
  const { activeTab, onChangeTab, onBack } = props;
  return (
    <main className="flex min-h-0 min-w-0 flex-1 flex-col bg-[var(--surface)] md:flex-row">
      <aside className="shrink-0 border-b border-[var(--border-subtle)] bg-[var(--surface-2)] p-3 md:w-[var(--sidebar-width)] md:border-r md:border-b-0 md:p-4">
        <h1 className="flex h-control-md items-center px-1 text-body font-semibold tracking-tight">Settings</h1>
        <button type="button" aria-label="Back from settings" onClick={onBack}
          className="mb-3 flex w-full items-center gap-2 border-b border-[var(--border-subtle)] px-2 py-2 text-body-sm hover:bg-[var(--surface-hover)] focus-visible:outline-2 focus-visible:outline-[var(--accent)]">
          <ChevronLeft size={16} aria-hidden />Back
        </button>
        <nav aria-label="Settings sections" className="flex flex-wrap gap-1 md:flex-col">
          {sections.map(({ id, label, icon: Icon }) => (
            <button key={id} type="button" onClick={() => onChangeTab(id)}
              aria-current={activeTab === id ? 'page' : undefined}
              className={`flex items-center gap-3 rounded-ds-sm px-2 py-2 text-body-sm font-medium focus-visible:outline-2 focus-visible:outline-[var(--accent)] md:px-3 md:text-body ${activeTab === id
                ? 'bg-[var(--accent-tint)] text-[var(--accent)]'
                : 'text-[var(--ink-secondary)] hover:bg-[var(--surface-hover)]'}`}>
              <Icon size={16} className="hidden sm:block" />{label}
            </button>
          ))}
        </nav>
      </aside>
      {sections.map(({ id, component: Section }) => (
        <div key={id} hidden={activeTab !== id} className="min-h-0 min-w-0 flex-1 overflow-y-auto">
          <div className="mx-auto max-w-[844px] px-4 py-5 md:p-8">
            <Section {...props} />
          </div>
        </div>
      ))}
    </main>
  );
}
