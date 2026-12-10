import { useRef } from 'react';
import type { KeyboardEvent, PointerEvent } from 'react';

interface ResizeHandleProps {
  orientation: 'vertical' | 'horizontal';
  value: number;
  min: number;
  max: number;
  defaultValue: number;
  onChange: (value: number) => void;
  /** Dragging left (or up) grows the panel, e.g. a right or bottom panel. */
  invert?: boolean;
  /** Pixels per unit of value; e.g. container width / 100 when value is a percentage. */
  pxPerUnit?: number;
  label: string;
}

const KEY_STEP = 16;

export function ResizeHandle({ orientation, value, min, max, defaultValue, onChange, invert, pxPerUnit = 1, label }: ResizeHandleProps) {
  const ref = useRef<HTMLDivElement>(null);
  const vertical = orientation === 'vertical';
  const clamp = (v: number) => Math.round(Math.min(max, Math.max(min, v)) * 10) / 10;

  const onPointerDown = (e: PointerEvent<HTMLDivElement>) => {
    e.preventDefault();
    const start = vertical ? e.clientX : e.clientY;
    const base = value;
    ref.current?.setAttribute('data-dragging', 'true');
    document.body.style.cursor = vertical ? 'col-resize' : 'row-resize';
    document.body.style.userSelect = 'none';
    const move = (ev: globalThis.PointerEvent) => {
      const delta = ((vertical ? ev.clientX : ev.clientY) - start) / pxPerUnit;
      onChange(clamp(base + (invert ? -delta : delta)));
    };
    const up = () => {
      ref.current?.removeAttribute('data-dragging');
      document.body.style.cursor = '';
      document.body.style.userSelect = '';
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', up);
    };
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', up);
  };

  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    const keys = vertical ? ['ArrowLeft', 'ArrowRight'] : ['ArrowUp', 'ArrowDown'];
    if (e.key === 'Home' || e.key === 'End') {
      e.preventDefault();
      onChange(e.key === 'Home' ? min : max);
      return;
    }
    const i = keys.indexOf(e.key);
    if (i < 0) return;
    e.preventDefault();
    const step = ((i === 0 ? -KEY_STEP : KEY_STEP) / pxPerUnit) * (invert ? -1 : 1);
    onChange(clamp(value + step));
  };

  return (
    <div
      ref={ref}
      role="separator"
      aria-orientation={vertical ? 'vertical' : 'horizontal'}
      aria-label={label}
      aria-valuenow={value}
      aria-valuemin={min}
      aria-valuemax={max}
      tabIndex={0}
      title={`${label} · double-click to reset`}
      onPointerDown={onPointerDown}
      onDoubleClick={() => onChange(defaultValue)}
      onKeyDown={onKeyDown}
      className={`group relative z-10 shrink-0 touch-none outline-none ${
        vertical ? '-mx-[var(--space-1)] w-2 cursor-col-resize' : '-my-[var(--space-1)] h-2 cursor-row-resize'
      }`}
    >
      <span
        aria-hidden="true"
        className={`pointer-events-none absolute bg-transparent transition-colors group-hover:bg-[var(--accent)] group-focus-visible:bg-[var(--accent)] group-data-[dragging=true]:bg-[var(--accent)] ${
          vertical ? 'inset-y-0 left-[var(--space-1)] w-px' : 'inset-x-0 top-[var(--space-1)] h-px'
        }`}
      />
    </div>
  );
}
