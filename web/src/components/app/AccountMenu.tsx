import { Compass, Moon, Settings, Sun } from 'lucide-react';
import { workspaceBudget, type BudgetTarget } from '../settings/BudgetEditor';
import { type SettingsTab } from '../settings/SettingsView';
import { errorText } from '../../lib/client';

type Props = {
  pendingPairs: number;
  canTour: boolean;
  dark: boolean;
  settingsTab: SettingsTab;
  openSettings: (tab: SettingsTab, trigger?: HTMLElement) => void;
  startTour: () => void;
  toggleTheme: () => void;
  setBudgetEditor: (target: BudgetTarget) => void;
  disconnect: () => Promise<void>;
  setError: (message: string) => void;
  onClose: () => void;
};

export function AccountMenu({ pendingPairs, canTour, dark, settingsTab, openSettings, startTour, toggleTheme, setBudgetEditor, disconnect, setError, onClose }: Props) {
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
    <button className="account-action" type="button" onClick={() => { toggleTheme(); onClose(); }}>
      {dark ? <Sun size={15} aria-hidden /> : <Moon size={15} aria-hidden />}
      {dark ? 'Light theme' : 'Dark theme'}
    </button>
    <button className="account-action" type="button" onClick={() => { setBudgetEditor(workspaceBudget); onClose(); }}>
      Workspace budget
    </button>
    <button className="account-action" type="button" onClick={() => void disconnect().catch((error) => setError(errorText(error)))}>
      Forget paired node
    </button>
  </div>;
}
