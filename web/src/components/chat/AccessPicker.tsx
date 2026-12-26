import { useEffect, useRef, useState } from 'react';
import { Icon } from 'virtual:legos-design-system';
import { errorText, type Client, type Schema } from '../../lib/client';
import { ACCESS_LEVELS, accessLabel, type AccessLevel } from '../../lib/accessLevels';

type Props = {
  api: Client;
  accessPath: string;
  activeEngine?: Schema['Engine'];
  iconOnly?: boolean;
};

export function AccessPicker({ api, accessPath, activeEngine, iconOnly }: Props) {
  const [open, setOpen] = useState(false);
  const [access, setAccess] = useState<Schema['ChatAccess']>();
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState('');
  const rootRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const menuRef = useRef<HTMLDivElement>(null);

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
      if (level !== undefined) {
        window.dispatchEvent(new CustomEvent('legos:access', { detail: { accessPath, data } }));
        setOpen(false);
        triggerRef.current?.focus();
      }
    } catch (err) {
      setError(errorText(err));
    } finally {
      setSaving(false);
    }
  }

  useEffect(() => {
    setAccess(undefined);
    void load();
    function sync(event: Event) {
      const { detail } = event as CustomEvent<{ accessPath: string; data: Schema['ChatAccess'] }>;
      if (detail.accessPath === accessPath) setAccess(detail.data);
    }
    window.addEventListener('legos:access', sync);
    return () => window.removeEventListener('legos:access', sync);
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

  useEffect(() => {
    const menu = menuRef.current;
    if (!open || saving || !menu || menu.contains(document.activeElement)) return;
    const items = Array.from(menu.querySelectorAll<HTMLElement>('[role^="menuitem"]:not(:disabled)'));
    (items.find((el) => el.getAttribute('aria-checked') === 'true') ?? items[0])?.focus();
  }, [open, saving]);

  function onMenuKey(event: React.KeyboardEvent<HTMLDivElement>) {
    const keys = ['ArrowDown', 'ArrowUp', 'Home', 'End'];
    if (!keys.includes(event.key)) return;
    event.preventDefault();
    const items = Array.from(event.currentTarget.querySelectorAll<HTMLElement>('[role^="menuitem"]:not(:disabled)'));
    if (!items.length) return;
    const at = items.indexOf(document.activeElement as HTMLElement);
    const next = event.key === 'Home' ? 0
      : event.key === 'End' ? items.length - 1
      : (at + (event.key === 'ArrowDown' ? 1 : -1) + items.length) % items.length;
    items[next].focus();
  }

  function toggle() {
    const next = !open;
    setOpen(next);
    if (next && !saving) void load();
  }

  const level = access?.level;
  const label = level ? `Chat access level · ${accessLabel(level)}` : 'Chat access level';
  return <div
    className="access-picker"
    ref={rootRef}
    onBlur={(event) => {
      if (open && event.relatedTarget && !event.currentTarget.contains(event.relatedTarget as Node)) setOpen(false);
    }}
  >
    <button
      ref={triggerRef}
      type="button"
      className="access-trigger"
      data-level={level}
      title={!access && error ? error : label}
      aria-label={label}
      aria-haspopup="menu"
      aria-expanded={open}
      onClick={toggle}
    >
      <Icon name="shield" size={14} />
      {!iconOnly && <>
        {(level || error) && <span>{level ? accessLabel(level) : 'Unavailable'}</span>}
        <Icon name="chevronDown" size={12} />
      </>}
    </button>
    {open && <div className="access-menu">
      <div className="access-menu-heading">Access level</div>
      <div role="menu" aria-label="Chat access level" ref={menuRef} onKeyDown={onMenuKey}>
        {ACCESS_LEVELS.map((item) => {
          const blocked = item.id === 'plan' && askOnly;
          const selected = level === item.id;
          return <button
            key={item.id}
            type="button"
            role="menuitemradio"
            tabIndex={-1}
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
          <button type="button" role="menuitem" tabIndex={-1} className="access-row" disabled={saving} onClick={() => void load(null)}>
            <Icon name="refresh" size={14} />
            <span className="access-row-text"><span className="access-row-label">Follow default ({accessLabel(access.default)})</span></span>
          </button>
        </>}
      </div>
      {askOnly && <p className="access-menu-note">This engine asks before every change at any level.</p>}
      {error && <p role="alert" className="form-error">{error}</p>}
    </div>}
  </div>;
}
