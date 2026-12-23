import { useState, type ComponentType } from 'react';
import { LoaderCircle } from 'lucide-react';
import { BTN } from './OnboardingV3';

/** A card's button: on press the label folds away and the pill becomes a spinner until the action lands. */
export function MorphButton({ icon: Icon, label, tone = 'quietSm', className = '', disabled, onClick }: {
  icon: ComponentType<{ className?: string }>;
  label: string;
  tone?: 'accentSm' | 'quietSm';
  className?: string;
  disabled?: boolean;
  onClick: () => void;
}) {
  const [busy, setBusy] = useState(false);
  const press = () => {
    if (busy) return;
    setBusy(true);
    window.setTimeout(() => { setBusy(false); onClick(); }, 700);
  };
  return (
    <button type="button" className={`btn-morph ${BTN[tone]} ${className}`} disabled={disabled} aria-busy={busy} aria-disabled={busy} onClick={press}>
      <span className="btn-morph-icon"><Icon className="h-3.5 w-3.5" /><LoaderCircle className="h-3.5 w-3.5 animate-spin" /></span>
      <span className="btn-morph-label"><span>{label}</span></span>
    </button>
  );
}
