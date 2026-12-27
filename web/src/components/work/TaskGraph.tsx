import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent, type PointerEvent } from 'react';
import { Maximize2, ZoomIn, ZoomOut } from 'lucide-react';
import { Status } from 'virtual:legos-design-system';
import { AgentIcon } from '../agents/AgentIcon';
import type { Schema } from '../../lib/client';
import { graph, type Job } from '../../lib/tasks';

const WIDTH = 208, HEIGHT = 88, GAP_X = 56, GAP_Y = 16;
const clamp = (zoom: number) => Math.min(2, Math.max(0.4, zoom));

/** The jobs of a task, from left to right by what they wait for. */
export function TaskGraph({ jobs, agents, onOpen }: { jobs: Job[]; agents: Schema['Agent'][]; onOpen: (jobId: string) => void }) {
  const { nodes, edges } = useMemo(() => graph(jobs), [jobs]);
  const columns = Math.max(...nodes.map(({ column }) => column)) + 1;
  const tallest = Math.max(...nodes.map(({ row }) => row)) + 1;
  const width = columns * WIDTH + (columns - 1) * GAP_X;
  const height = tallest * HEIGHT + (tallest - 1) * GAP_Y;
  const places = new Map(nodes.map((node) => {
    const inColumn = nodes.filter(({ column }) => column === node.column).length;
    const top = (height - inColumn * HEIGHT - (inColumn - 1) * GAP_Y) / 2;
    return [node.job.key, { x: node.column * (WIDTH + GAP_X), y: top + node.row * (HEIGHT + GAP_Y) }];
  }));
  const frame = useRef<HTMLDivElement>(null);
  const [view, setView] = useState({ x: 0, y: 0, zoom: 1 });
  const drag = useRef<{ x: number; y: number; moved: boolean } | null>(null);

  const fit = useCallback(() => {
    const box = frame.current;
    if (!box) return;
    const zoom = clamp(Math.min(1, (box.clientWidth - 32) / width, (box.clientHeight - 32) / height));
    setView({ zoom, x: (box.clientWidth - width * zoom) / 2, y: (box.clientHeight - height * zoom) / 2 });
  }, [width, height]);
  useLayoutEffect(fit, [fit]);
  /** Zooms around a point of the frame, its middle without one. */
  const zoomBy = useCallback((factor: number, at?: { x: number; y: number }) => setView((old) => {
    const box = frame.current;
    const point = at || { x: (box?.clientWidth || 0) / 2, y: (box?.clientHeight || 0) / 2 };
    const zoom = clamp(old.zoom * factor);
    return { zoom, x: point.x - (point.x - old.x) * zoom / old.zoom, y: point.y - (point.y - old.y) * zoom / old.zoom };
  }), []);
  // React listens to the wheel passively, and the page would scroll or zoom as well.
  useEffect(() => {
    const box = frame.current;
    if (!box) return;
    const wheel = (event: WheelEvent) => {
      if (!event.ctrlKey && !event.metaKey) return;
      event.preventDefault();
      const { left, top } = box.getBoundingClientRect();
      zoomBy(Math.exp(-event.deltaY / 200), { x: event.clientX - left, y: event.clientY - top });
    };
    box.addEventListener('wheel', wheel, { passive: false });
    return () => box.removeEventListener('wheel', wheel);
  }, [zoomBy]);

  function move(event: PointerEvent<HTMLDivElement>) {
    const from = drag.current;
    if (!from) return;
    const dx = event.clientX - from.x, dy = event.clientY - from.y;
    if (!from.moved && Math.hypot(dx, dy) < 4) return;
    if (!from.moved) event.currentTarget.setPointerCapture(event.pointerId);
    drag.current = { x: event.clientX, y: event.clientY, moved: true };
    setView((old) => ({ ...old, x: old.x + dx, y: old.y + dy }));
  }
  function keys(event: KeyboardEvent) {
    if (event.target !== event.currentTarget) return;
    const steps: Record<string, [number, number]> = { ArrowLeft: [40, 0], ArrowRight: [-40, 0], ArrowUp: [0, 40], ArrowDown: [0, -40] };
    const step = steps[event.key];
    if (step) setView((old) => ({ ...old, x: old.x + step[0], y: old.y + step[1] }));
    else if (event.key === '+' || event.key === '=') zoomBy(1.2);
    else if (event.key === '-') zoomBy(1 / 1.2);
    else if (event.key === '0') fit();
    else return;
    event.preventDefault();
  }

  return <div className="task-graph">
    <div ref={frame} className="task-graph-frame" role="group" aria-label="Jobs and what they wait for. Drag to move, plus and minus to zoom, 0 to fit" tabIndex={0}
      onPointerDown={(event) => { if (event.button === 0) drag.current = { x: event.clientX, y: event.clientY, moved: false }; }}
      onPointerMove={move} onPointerUp={() => { if (!drag.current?.moved) drag.current = null; }} onPointerCancel={() => { drag.current = null; }}
      onClickCapture={(event) => { if (drag.current?.moved) { event.preventDefault(); event.stopPropagation(); } drag.current = null; }} onKeyDown={keys}>
      <div style={{ width, height, transform: `translate(${view.x}px, ${view.y}px) scale(${view.zoom})` }}>
        <svg width={width} height={height} aria-hidden>
          {edges.map(([from, to]) => {
            const a = places.get(from)!, b = places.get(to)!;
            const x1 = a.x + WIDTH, y1 = a.y + HEIGHT / 2, x2 = b.x, y2 = b.y + HEIGHT / 2, half = (x2 - x1) / 2;
            return <path key={`${from}:${to}`} d={`M${x1} ${y1} C${x1 + half} ${y1} ${x2 - half} ${y2} ${x2} ${y2}`} />;
          })}
        </svg>
        {nodes.map(({ job }) => {
          const agent = agents.find(({ id }) => id === job.agentId);
          const waited = edges.filter(([from]) => from === job.key).length;
          return <button key={job.id} type="button" data-state={job.state} style={{ left: places.get(job.key)!.x, top: places.get(job.key)!.y, width: WIDTH, height: HEIGHT }} onClick={() => onOpen(job.id)}>
            <span className="task-node-head">{agent && <AgentIcon agent={agent} size="xs" />}<span>{agent?.name || job.agentName}</span><Status state={job.state}>{job.label}</Status></span>
            <strong>{job.title}</strong>
            {waited > 0 && <small>Needed by {waited}</small>}
          </button>;
        })}
      </div>
    </div>
    <div className="task-graph-tools" role="group" aria-label="Zoom">
      <button type="button" className="icon-button" aria-label="Zoom out" title="Zoom out" onClick={() => zoomBy(1 / 1.2)}><ZoomOut size={14} aria-hidden /></button>
      <span>{Math.round(view.zoom * 100)}%</span>
      <button type="button" className="icon-button" aria-label="Zoom in" title="Zoom in" onClick={() => zoomBy(1.2)}><ZoomIn size={14} aria-hidden /></button>
      <button type="button" className="icon-button" aria-label="Fit" title="Fit" onClick={fit}><Maximize2 size={14} aria-hidden /></button>
    </div>
  </div>;
}
