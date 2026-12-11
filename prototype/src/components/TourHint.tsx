import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { FOCUS } from './OnboardingV3';

export interface TourStep {
  target: string;
  title: string;
  body: string;
}

const GAP = 12;
const EDGE = 8;

function place(r: DOMRect, w: number, h: number) {
  const vw = window.innerWidth;
  const vh = window.innerHeight;
  const clampY = (y: number) => Math.min(Math.max(y, EDGE), vh - h - EDGE);
  const clampX = (x: number) => Math.min(Math.max(x, EDGE), vw - w - EDGE);
  if (r.right + GAP + w <= vw - EDGE) return { left: r.right + GAP, top: clampY(r.top) };
  if (r.left - GAP - w >= EDGE) return { left: r.left - GAP - w, top: clampY(r.top) };
  if (r.top - GAP - h >= EDGE) return { left: clampX(r.left), top: r.top - GAP - h };
  return { left: clampX(r.left), top: Math.min(r.bottom + GAP, vh - h - EDGE) };
}

export function Tour({ steps, onDone }: { steps: TourStep[]; onDone: () => void }) {
  const [i, setI] = useState(0);
  const [rect, setRect] = useState<DOMRect | null>(null);
  const [pos, setPos] = useState({ left: 0, top: 0 });
  const cardRef = useRef<HTMLDivElement>(null);
  const step = steps[i];
  const last = i === steps.length - 1;

  useLayoutEffect(() => {
    const measure = () => {
      const el = document.querySelector(`[data-tour="${step.target}"]`);
      const r = el?.getBoundingClientRect() ?? null;
      setRect(r);
      const card = cardRef.current;
      if (r && card) setPos(place(r, card.offsetWidth, card.offsetHeight));
    };
    measure();
    window.addEventListener('resize', measure);
    return () => window.removeEventListener('resize', measure);
  }, [step]);

  useEffect(() => {
    cardRef.current?.focus();
  }, [i]);

  const next = () => (last ? onDone() : setI(i + 1));

  return (
    <div
      className="fixed inset-0 z-50"
      onKeyDown={(e) => {
        if (e.key === 'Escape') onDone();
      }}
    >
      {rect ? (
        <div
          aria-hidden="true"
          className="pointer-events-none fixed rounded-ds-md ring-2 ring-[var(--accent)] shadow-[0_0_0_9999px_var(--scrim)]"
          style={{ left: rect.left - 2, top: rect.top - 2, width: rect.width + 4, height: rect.height + 4 }}
        />
      ) : null}
      <div
        ref={cardRef}
        role="dialog"
        aria-label={step.title}
        tabIndex={-1}
        className="fixed w-72 rounded-ds-lg border border-[var(--border-strong)] bg-[var(--surface)] p-4 shadow-[var(--shadow-pop)] focus:outline-none"
        style={{ left: pos.left, top: pos.top }}
      >
        <div className="font-display text-body font-semibold text-[var(--ink)]">{step.title}</div>
        <p className="mt-1 text-body-sm text-[var(--ink-secondary)]">{step.body}</p>
        <div className="mt-4 flex items-center gap-2">
          <span className="mr-auto font-mono text-mono-sm text-[var(--ink-muted)] tabular-nums">
            {i + 1} of {steps.length}
          </span>
          <button
            type="button"
            onClick={onDone}
            className={`rounded-ds-pill px-3 py-1 text-label text-[var(--ink-muted)] hover:bg-[var(--surface-hover)] hover:text-[var(--ink)] ${FOCUS}`}
          >
            Skip
          </button>
          <button
            type="button"
            onClick={next}
            className={`rounded-ds-pill bg-[var(--accent)] px-3 py-1 text-label font-medium text-[var(--on-accent)] hover:opacity-90 ${FOCUS}`}
          >
            {last ? 'Done' : 'Next'}
          </button>
        </div>
      </div>
    </div>
  );
}
