import { useEffect, useRef } from 'react';
import { Monitor, Moon, Sun, User, Wallet } from 'lucide-react';
import { workspaceBudget, type BudgetTarget } from '../settings/BudgetEditor';
import { THEMES, type Theme } from '../../lib/theme';

const themeIcons = { light: Sun, dark: Moon, system: Monitor };

export function Avatar({ name }: { name?: string | null }) {
  const initials = name?.trim().split(/\s+/).slice(0, 2).map((word) => Array.from(word)[0]).join('').toUpperCase();
  return <>{initials || <User size={14} aria-hidden />}</>;
}

export function AccountMenu({ name, nodeName, theme, onTheme, setBudgetEditor, onClose }: {
  name?: string | null;
  nodeName: string;
  theme: Theme;
  onTheme: (theme: Theme) => void;
  setBudgetEditor: (target: BudgetTarget) => void;
  onClose: () => void;
}) {
  const menu = useRef<HTMLDivElement>(null);
  useEffect(() => {
    function onPointerDown(event: PointerEvent) {
      const target = event.target as Element;
      if (!menu.current?.contains(target) && !target.closest('.account-avatar')) onClose();
    }
    function onKeyDown(event: KeyboardEvent) { if (event.key === 'Escape') onClose(); }
    document.addEventListener('pointerdown', onPointerDown);
    document.addEventListener('keydown', onKeyDown);
    return () => {
      document.removeEventListener('pointerdown', onPointerDown);
      document.removeEventListener('keydown', onKeyDown);
    };
  }, [onClose]);
  const at = THEMES.findIndex(({ value }) => value === theme);
  const next = THEMES[(at + 1) % THEMES.length];
  const ThemeIcon = themeIcons[theme];
  const themeLabel = `Theme: ${THEMES[at].label}. Switch to ${next.label}`;
  return <div ref={menu} className="account-menu" role="region" aria-label="Account">
    <div className="account-profile">
      <span className="account-avatar" aria-hidden><Avatar name={name} /></span>
      <span className="min-w-0 flex-1">
        <strong className="block truncate">{name || 'You'}</strong>
        <small className="block truncate">Connected to {nodeName}</small>
      </span>
      <button type="button" className="icon-button" aria-label={themeLabel} title={themeLabel} onClick={() => onTheme(next.value)}><ThemeIcon size={15} aria-hidden /></button>
    </div>
    <button className="account-action" type="button" onClick={() => { setBudgetEditor(workspaceBudget); onClose(); }}>
      <Wallet size={15} aria-hidden />
      Workspace budget
    </button>
  </div>;
}
