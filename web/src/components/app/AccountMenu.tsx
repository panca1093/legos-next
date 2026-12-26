import { Compass, Settings } from 'lucide-react';
import { Segmented } from 'virtual:legos-design-system';
import { workspaceBudget, type BudgetTarget } from '../settings/BudgetEditor';
import { type SettingsTab } from '../settings/SettingsView';
import { errorText } from '../../lib/client';
import { THEMES, type Theme } from '../../lib/theme';

type Props = {
  pendingPairs: number;
  canTour: boolean;
  theme: Theme;
  settingsTab: SettingsTab;
  openSettings: (tab: SettingsTab, trigger?: HTMLElement) => void;
  startTour: () => void;
  onTheme: (theme: Theme) => void;
  setBudgetEditor: (target: BudgetTarget) => void;
  disconnect: () => Promise<void>;
  setError: (message: string) => void;
  onClose: () => void;
};

export function AccountMenu({ pendingPairs, canTour, theme, settingsTab, openSettings, startTour, onTheme, setBudgetEditor, disconnect, setError, onClose }: Props) {
  return <div className="account-menu" onKeyDown={(event) => { if (event.key === 'Escape') onClose(); }}>
    <button className="account-action" type="button" onClick={(event) => {
      const avatar = event.currentTarget.closest('.workbench-body')?.querySelector<HTMLButtonElement>('.account-avatar');
      openSettings(settingsTab, avatar ?? undefined);
      onClose();
    }}>
      <Settings size={15} aria-hidden />
      Settings, MCP &amp; skills
      {pendingPairs > 0 && <span className="nav-badge" aria-label={`${pendingPairs} pending device approval`}>{pendingPairs}</span>}
    </button>
    <button className="account-action" type="button" disabled={!canTour} onClick={startTour}>
      <Compass size={15} aria-hidden />
      Show me around
    </button>
    <div className="account-theme">
      <Segmented label="Theme" value={theme} options={[...THEMES]} onChange={(value) => onTheme(value as Theme)} />
    </div>
    <button className="account-action" type="button" onClick={() => { setBudgetEditor(workspaceBudget); onClose(); }}>
      Workspace budget
    </button>
    <button className="account-action" type="button" onClick={() => void disconnect().catch((error) => setError(errorText(error)))}>
      Forget paired node
    </button>
  </div>;
}
