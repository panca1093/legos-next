import { useState } from 'react';
import { Check, Copy, Download, Lock } from 'lucide-react';
import { ENGINES } from '../data/initialData';
import { FOUND_IN_HARNESSES, type FoundItem } from '../data/agentHome';
import type { AgentProfile, EngineId, McpServer } from '../types/studio';

const ENGINE_IDS = Object.keys(ENGINES) as EngineId[];

function Chip({ on, label, onClick }: { on: boolean; label: string; onClick: () => void }) {
  return (
    <button
      type="button"
      aria-pressed={on}
      onClick={onClick}
      className={`rounded-ds-md border px-2 py-1 text-label ${on ? 'border-[var(--accent)] bg-[var(--surface-hover)] text-[var(--ink)]' : 'border-[var(--border-subtle)] text-[var(--ink-muted)] hover:text-[var(--ink)]'}`}
    >
      {label}
    </button>
  );
}

/** "Found in your harnesses" (G12 D52): a read-only scan; Copy brings an item into Studio, inherited ones stay where they are. */
export function FoundInHarnesses({ kind, onCopy }: { kind: FoundItem['kind']; onCopy: (item: FoundItem) => void }) {
  const [copied, setCopied] = useState<string[]>([]);
  const items = FOUND_IN_HARNESSES.filter((i) => i.kind === kind);
  return (
    <section aria-label="Found in your harnesses" className="space-y-2 rounded-ds-md border border-[var(--border-subtle)] bg-[var(--surface)] p-4">
      <div>
        <h3 className="text-body font-semibold text-[var(--ink)]">Found in your harnesses</h3>
        <p className="text-label text-[var(--ink-muted)]">Read from each harness's own config. Nothing there is changed; Copy keeps tokens sealed in Studio.</p>
      </div>
      <ul className="divide-y divide-[var(--border-subtle)]">
        {items.map((item) => {
          const done = item.inStudio || copied.includes(item.id);
          return (
            <li key={item.id} className="flex items-center justify-between gap-3 py-2">
              <div className="min-w-0">
                <div className="text-body text-[var(--ink)]">{item.name} <span className="text-label text-[var(--ink-muted)]">· {ENGINES[item.harness].name}</span></div>
                <div className="text-label text-[var(--ink-muted)]">{item.detail}</div>
              </div>
              {item.origin === 'inherited' ? (
                <span className="flex items-center gap-1 text-label text-[var(--ink-muted)]" title="Keeps working for this harness's agents on its own">
                  <Lock className="h-3.5 w-3.5" aria-hidden /> Inherited
                </span>
              ) : done ? (
                <span className="flex items-center gap-1 text-label text-[var(--ok)]"><Check className="h-3.5 w-3.5" aria-hidden /> In Studio</span>
              ) : (
                <button
                  type="button"
                  onClick={() => { setCopied((c) => [...c, item.id]); onCopy(item); }}
                  className="flex items-center gap-1 rounded-ds-md border border-[var(--border-subtle)] px-2 py-1 text-label text-[var(--ink-secondary)] hover:bg-[var(--surface-hover)]"
                >
                  <Copy className="h-3.5 w-3.5" aria-hidden /> Copy
                </button>
              )}
            </li>
          );
        })}
      </ul>
    </section>
  );
}

/** Per-server scope (G12 D50, D51, D53): by harness, per-agent exceptions, a tool allow-list per agent, Install in a harness. */
export function ServerScope({ server, agents, onChange }: { server: McpServer; agents: AgentProfile[]; onChange: (next: McpServer) => void }) {
  const [toolsFor, setToolsFor] = useState<string | null>(null);
  const harnesses = server.harnesses ?? ENGINE_IDS;
  const reaches = (a: AgentProfile) =>
    !server.agentsOff?.includes(a.id) && (server.agentsOn?.includes(a.id) || harnesses.includes(a.engine));
  const toggleHarness = (e: EngineId) =>
    onChange({ ...server, harnesses: harnesses.includes(e) ? harnesses.filter((h) => h !== e) : [...harnesses, e] });
  const toggleAgent = (a: AgentProfile) => {
    const byHarness = harnesses.includes(a.engine);
    const off = new Set(server.agentsOff ?? []);
    const on = new Set(server.agentsOn ?? []);
    if (reaches(a)) { if (byHarness) off.add(a.id); else on.delete(a.id); }
    else { off.delete(a.id); if (!byHarness) on.add(a.id); }
    onChange({ ...server, agentsOff: [...off], agentsOn: [...on] });
  };
  const allowed = (agentId: string) => server.toolsAllowed?.[agentId] ?? server.tools;
  const toggleTool = (agentId: string, tool: string) => {
    const cur = allowed(agentId);
    const next = cur.includes(tool) ? cur.filter((t) => t !== tool) : [...cur, tool];
    onChange({ ...server, toolsAllowed: { ...server.toolsAllowed, [agentId]: next } });
  };
  const installed = server.installedIn ?? [];

  return (
    <div className="mt-3 space-y-3 border-t border-[var(--border-subtle)] pt-3">
      <div className="space-y-1">
        <div className="text-label font-medium text-[var(--ink-secondary)]">Available to agents on</div>
        <div className="flex flex-wrap gap-2">
          {ENGINE_IDS.map((e) => <Chip key={e} on={harnesses.includes(e)} label={ENGINES[e].name} onClick={() => toggleHarness(e)} />)}
        </div>
        {server.source ? <p className="text-label text-[var(--ink-muted)]">Default from where it was found: {server.source}</p> : null}
      </div>
      <div className="space-y-1">
        <div className="text-label font-medium text-[var(--ink-secondary)]">Agents</div>
        <ul className="space-y-1">
          {agents.map((a) => (
            <li key={a.id} className="space-y-1">
              <div className="flex items-center justify-between gap-2">
                <label className="flex cursor-pointer items-center gap-2 text-body text-[var(--ink)]">
                  <input type="checkbox" checked={reaches(a)} onChange={() => toggleAgent(a)} className="h-4 w-4 accent-[var(--accent-bright)]" />
                  {a.name} <span className="text-label text-[var(--ink-muted)]">· {ENGINES[a.engine].name}</span>
                </label>
                {reaches(a) ? (
                  <button type="button" onClick={() => setToolsFor(toolsFor === a.id ? null : a.id)} className="text-label text-[var(--accent)] hover:underline">
                    {allowed(a.id).length === server.tools.length ? 'All tools' : `${allowed(a.id).length} of ${server.tools.length} tools`}
                  </button>
                ) : null}
              </div>
              {toolsFor === a.id ? (
                <div className="flex flex-wrap gap-2 pl-6">
                  {server.tools.map((t) => <Chip key={t} on={allowed(a.id).includes(t)} label={t} onClick={() => toggleTool(a.id, t)} />)}
                </div>
              ) : null}
            </li>
          ))}
        </ul>
      </div>
      <div className="space-y-1">
        <div className="text-label font-medium text-[var(--ink-secondary)]">Install in a harness, for use outside Studio</div>
        <div className="flex flex-wrap gap-2">
          {ENGINE_IDS.map((e) => (
            <button
              key={e}
              type="button"
              aria-pressed={installed.includes(e)}
              onClick={() => onChange({ ...server, installedIn: installed.includes(e) ? installed.filter((h) => h !== e) : [...installed, e] })}
              className={`flex items-center gap-1 rounded-ds-md border px-2 py-1 text-label ${installed.includes(e) ? 'border-[var(--ok)] text-[var(--ok)]' : 'border-[var(--border-subtle)] text-[var(--ink-muted)] hover:text-[var(--ink)]'}`}
            >
              {installed.includes(e) ? <Check className="h-3.5 w-3.5" aria-hidden /> : <Download className="h-3.5 w-3.5" aria-hidden />}
              {ENGINES[e].name}
            </button>
          ))}
        </div>
      </div>
    </div>
  );
}
