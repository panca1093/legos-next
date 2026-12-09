import { useEffect, useRef, useState } from 'react';
import { ShieldCheck } from 'lucide-react';
import { Icon } from 'virtual:legos-design-system';
import { errorText, type Client, type Schema } from '../lib/client';

type Level = Schema['ChatAccess']['level'];

type Props = {
  api: Client;
  accessPath: string;
  activeEngine?: Schema['Engine'];
};

const LEVELS: { id: Level; label: string; desc: string }[] = [
  { id: 'plan', label: 'Plan', desc: 'Read and plan; nothing is edited' },
  { id: 'accept-edits', label: 'Accept edits', desc: 'Edits run without asking; commands still ask' },
  { id: 'full-access', label: 'Full access', desc: 'No prompts: runs commands and edits files on its own' },
];

const labelOf = (level: Level) => LEVELS.find((item) => item.id === level)?.label || level;

export function AccessPicker({ api, accessPath, activeEngine }: Props) {
  const [open, setOpen] = useState(false);
  const [access, setAccess] = useState<Schema['ChatAccess']>();
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState('');
  const rootRef = useRef<HTMLDivElement>(null);

  const readOnlyUnsupported = activeEngine?.capabilities?.read_only_mode === false;

  async function load(level?: Level | null) {
    setSaving(true);
    setError('');
    try {
      const { data } = await api.request<Schema['ChatAccess']>(
        accessPath,
        level === undefined ? 'GET' : 'POST',
        level === undefined ? undefined : { level },
      );
      setAccess(data);
    } catch (err) {
      setError(errorText(err));
    } finally {
      setSaving(false);
    }
  }

  useEffect(() => {
    setAccess(undefined);
    void load();
  }, [accessPath]);

  useEffect(() => {
    if (!open) return;
    function onPointer(event: MouseEvent) {
      if (rootRef.current && !rootRef.current.contains(event.target as Node)) setOpen(false);
    }
    function onKey(event: KeyboardEvent) {
      if (event.key === 'Escape') setOpen(false);
    }
    document.addEventListener('mousedown', onPointer);
    document.addEventListener('keydown', onKey);
    return () => {
      document.removeEventListener('mousedown', onPointer);
      document.removeEventListener('keydown', onKey);
    };
  }, [open]);

  function toggle() {
    const next = !open;
    setOpen(next);
    if (next && !saving) void load();
  }

  const followsDefault = access?.source === 'default';
  const options: { key: string; value: Level | null; label: string; desc?: string; selected: boolean; disabled?: boolean }[] = [
    {
      key: 'default',
      value: null,
      label: `Use default${access ? ` (${labelOf(access.default)})` : ''}`,
      selected: followsDefault,
    },
    ...LEVELS.map((item) => ({
      key: item.id,
      value: item.id,
      label: item.label,
      desc: item.id === 'plan' && readOnlyUnsupported ? 'This engine cannot enforce read-only mode' : item.desc,
      selected: !followsDefault && access?.level === item.id,
      disabled: item.id === 'plan' && readOnlyUnsupported,
    })),
  ];

  return <div className="engine-picker access-picker" ref={rootRef}>
    <button
      type="button"
      className="engine-picker-trigger"
      aria-label="Chat access level"
      aria-haspopup="dialog"
      aria-expanded={open}
      onClick={toggle}
    >
      <ShieldCheck size={15} aria-hidden />
      {access && <span className={access.level === 'full-access' ? 'engine-picker-badge' : undefined}>{labelOf(access.level)}</span>}
    </button>
    {open && <div className="engine-picker-popover" role="dialog" aria-label="Chat access level">
      <ul className="engine-picker-list" role="listbox" aria-label="Access levels">
        {options.map((option) => <li key={option.key}>
          <button
            type="button"
            role="option"
            aria-selected={option.selected}
            disabled={saving || option.disabled}
            className={`engine-picker-option${option.selected ? ' is-selected' : ''}${option.value === 'full-access' ? ' is-warn' : ''}`}
            onClick={() => void load(option.value)}
          >
            <span className="engine-picker-option-main">
              <span className="engine-picker-check">{option.selected && <Icon name="check" size={12} />}</span>
              <span>{option.label}</span>
            </span>
            {option.desc && <span className="engine-picker-note">{option.desc}</span>}
          </button>
        </li>)}
      </ul>
      {readOnlyUnsupported && <p className="engine-picker-muted">This engine asks before every change at any level.</p>}
      {error && <p role="alert" className="form-error">{error}</p>}
    </div>}
  </div>;
}
