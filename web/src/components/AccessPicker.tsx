import { useEffect, useRef, useState } from 'react';
import { Icon } from 'virtual:legos-design-system';
import { errorText, type Client, type Schema } from '../lib/client';
import { ACCESS_LEVELS, accessLabel, type AccessLevel } from '../lib/accessLevels';

type Props = {
  api: Client;
  accessPath: string;
  activeEngine?: Schema['Engine'];
};

export function AccessPicker({ api, accessPath, activeEngine }: Props) {
  const [open, setOpen] = useState(false);
  const [access, setAccess] = useState<Schema['ChatAccess']>();
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState('');
  const rootRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);

  const askOnly = activeEngine?.capabilities?.read_only_mode === false;

  async function load(level?: AccessLevel | null) {
    setSaving(true);
    setError('');
    try {
      const { data } = await api.request<Schema['ChatAccess']>(
        accessPath,
        level === undefined ? 'GET' : 'POST',
        level === undefined ? undefined : { level },
      );
      setAccess(data);
      if (level !== undefined) setOpen(false);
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
      if (event.key !== 'Escape') return;
      setOpen(false);
      triggerRef.current?.focus();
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

  const level = access?.level;
  return <div className="access-picker" ref={rootRef}>
    <button
      ref={triggerRef}
      type="button"
      className="access-trigger"
      data-level={level}
      aria-label="Chat access level"
      aria-haspopup="menu"
      aria-expanded={open}
      onClick={toggle}
    >
      <Icon name="shield" size={14} />
      {level && <span>{accessLabel(level)}</span>}
      <Icon name="chevronDown" size={12} />
    </button>
    {open && <div className="access-menu" role="menu" aria-label="Chat access level">
      <div className="access-menu-heading">Access level</div>
      {ACCESS_LEVELS.map((item) => {
        const blocked = item.id === 'plan' && askOnly;
        const selected = level === item.id;
        return <button
          key={item.id}
          type="button"
          role="menuitemradio"
          aria-checked={selected}
          disabled={saving || blocked}
          className="access-row"
          data-level={item.id}
          onClick={() => void load(item.id)}
        >
          <Icon name={item.icon} size={14} />
          <span className="access-row-text">
            <span className="access-row-name">
              <span className="access-row-label">{item.label}</span>
              {access?.default === item.id && <span className="access-row-tag">Default</span>}
            </span>
            <small>{blocked ? 'This engine cannot enforce read-only mode' : item.desc}</small>
          </span>
          {selected && <Icon name="check" size={14} className="access-row-check" />}
        </button>;
      })}
      {access?.source === 'chat' && <>
        <div className="access-menu-sep" />
        <button type="button" role="menuitem" className="access-row" disabled={saving} onClick={() => void load(null)}>
          <Icon name="refresh" size={14} />
          <span className="access-row-text"><span className="access-row-label">Follow default ({accessLabel(access.default)})</span></span>
        </button>
      </>}
      {askOnly && <p className="access-menu-note">This engine asks before every change at any level.</p>}
      {error && <p role="alert" className="form-error">{error}</p>}
    </div>}
  </div>;
}
