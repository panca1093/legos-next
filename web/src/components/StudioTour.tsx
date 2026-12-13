import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { TourHint } from 'virtual:legos-design-system';

const STEPS = [
  { target: 'rail', title: 'The rail', body: 'Switch between Home, Sessions, the Board and Agents. Settings and the theme live in the account menu.' },
  { target: 'sidebar', title: 'The sidebar', body: 'Your agents, spaces and their sessions. Open any of them to pick up where you left off.' },
  { target: 'needs', title: 'Needs you', body: 'Approvals and reviews that wait for you show up here, so work never stalls unseen.' },
  { target: 'composer', title: 'The composer', body: 'Talk to your teammate here. Nothing starts until you accept a proposal.' },
];
const GAP = 12;
const EDGE = 8;

const element = (target: string) => {
  const found = document.querySelector<HTMLElement>(`[data-tour="${target}"]`);
  const box = found?.getBoundingClientRect();
  return box && box.width > 0 && box.height > 0 ? box : null;
};

function place(rect: DOMRect, width: number, height: number) {
  const clamp = (value: number, size: number, limit: number) => Math.min(Math.max(value, EDGE), limit - size - EDGE);
  if (rect.right + GAP + width <= innerWidth - EDGE) return { left: rect.right + GAP, top: clamp(rect.top, height, innerHeight) };
  if (rect.top - GAP - height >= EDGE) return { left: clamp(rect.left, width, innerWidth), top: rect.top - GAP - height };
  return { left: clamp(rect.left, width, innerWidth), top: clamp(rect.bottom + GAP, height, innerHeight) };
}

/** Client-only: makes no daemon call. Steps whose target is not on screen (phone) are skipped. */
export function StudioTour({ onDone }: { onDone: () => void }) {
  const [steps, setSteps] = useState<typeof STEPS>();
  useLayoutEffect(() => setSteps(STEPS.filter(({ target }) => element(target))), []);
  const [index, setIndex] = useState(0);
  const [rect, setRect] = useState<DOMRect | null>(null);
  const [pos, setPos] = useState({ left: EDGE, top: EDGE });
  const card = useRef<HTMLDivElement>(null);
  const step = steps?.[index];
  useEffect(() => { if (steps && !steps.length) onDone(); }, [steps, onDone]);
  useLayoutEffect(() => {
    if (!step) return;
    const measure = () => {
      const next = element(step.target);
      setRect(next);
      if (next && card.current) setPos(place(next, card.current.offsetWidth, card.current.offsetHeight));
    };
    measure();
    window.addEventListener('resize', measure);
    return () => window.removeEventListener('resize', measure);
  }, [step]);
  useEffect(() => { card.current?.querySelector('button')?.focus(); }, [step]);
  if (!step) return null;
  const next = () => index === (steps?.length ?? 0) - 1 ? onDone() : setIndex(index + 1);
  return <div className="fixed inset-0 z-50" onKeyDown={(event) => {
    if (event.key === 'Escape') { event.stopPropagation(); onDone(); }
    if (event.key === 'Tab') {
      const buttons = [...(card.current?.querySelectorAll('button') ?? [])];
      const edge = event.shiftKey ? buttons[0] : buttons.at(-1);
      if (buttons.length && document.activeElement === edge) { event.preventDefault(); (event.shiftKey ? buttons.at(-1) : buttons[0])?.focus(); }
    }
  }}>
    {rect && <div aria-hidden className="pointer-events-none fixed rounded-ds-md ring-2 ring-[var(--accent)] shadow-[0_0_0_9999px_var(--scrim)]"
      style={{ left: rect.left - 2, top: rect.top - 2, width: rect.width + 4, height: rect.height + 4 }} />}
    <div ref={card} role="dialog" aria-modal="true" aria-label={step.title} className="fixed w-72 max-w-[calc(100vw-1rem)]" style={pos}>
      <TourHint title={step.title} body={step.body} step={index + 1} total={steps?.length ?? 0} onNext={next} onSkip={onDone} />
    </div>
  </div>;
}
