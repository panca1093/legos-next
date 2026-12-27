import { useEffect, useRef, useState, type FormEvent, type ReactNode } from 'react';
import { AlertCircle, Check, ChevronDown, Plus, RefreshCw, SquareTerminal, Unlink } from 'lucide-react';
import { Button } from 'virtual:legos-design-system';
import { HarnessIcon } from '../agents/HarnessModelPicker';
import { errorText, pairNode, type PairedNode, type Schema } from '../../lib/client';

type UsageItem = Schema['Usage'];

export interface StatusBarProps {
  usage: UsageItem[];
  engines: Schema['Engine'][];
  onRefreshUsage: () => Promise<string | null>;
  nodes: PairedNode[];
  activeNode: PairedNode;
  connection: 'connecting' | 'connected' | 'offline';
  onSwitchNode: (nodeId: string) => void;
  onAddNode: (node: PairedNode) => Promise<void>;
  onForgetNode: () => Promise<void>;
  needsCount: number;
  onOpenNeeds: () => void;
  terminalOpen?: boolean;
  terminalCount?: number;
  onToggleTerminal?: () => void;
}

function engineLabel(engineId: string | undefined, engines: Schema['Engine'][]): string {
  const found = engines.find((engine) => engine.id === engineId);
  if (found?.name) return found.name;
  const key = (engineId || 'engine').replace(/^eng_/, '');
  return key.charAt(0).toUpperCase() + key.slice(1);
}

export function formatReset(resetsAt: string | null | undefined, nowMs: number): string {
  if (!resetsAt) return '';
  const target = Date.parse(resetsAt);
  if (!Number.isFinite(target)) return '';
  const diffMs = target - nowMs;
  if (diffMs <= 0) return 'now';
  const totalMin = Math.floor(diffMs / 60_000);
  if (totalMin < 1) return '<1m';
  if (totalMin < 60) return `${totalMin}m`;
  const totalHours = Math.floor(totalMin / 60);
  const mins = totalMin % 60;
  if (totalHours < 24) return mins > 0 ? `${totalHours}h ${mins}m` : `${totalHours}h`;
  const days = Math.floor(totalHours / 24);
  const hours = totalHours % 24;
  return hours > 0 ? `${days}d ${hours}h` : `${days}d`;
}

function windowLabel(window?: '5h' | 'weekly'): string {
  return window === 'weekly' ? 'Weekly' : '5h';
}

function Popover({
  open,
  onClose,
  label,
  children,
  className = '',
}: {
  open: boolean;
  onClose: () => void;
  label: string;
  children: ReactNode;
  className?: string;
}) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const onPointerDown = (event: MouseEvent) => {
      if (ref.current && !ref.current.parentElement?.contains(event.target as Node)) onClose();
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') onClose();
    };
    document.addEventListener('mousedown', onPointerDown);
    document.addEventListener('keydown', onKeyDown);
    return () => {
      document.removeEventListener('mousedown', onPointerDown);
      document.removeEventListener('keydown', onKeyDown);
    };
  }, [open, onClose]);
  if (!open) return null;
  return (
    <div
      ref={ref}
      role="dialog"
      aria-label={label}
      className={`status-popover ${className}`}
    >
      {children}
    </div>
  );
}

export interface NodeSwitcherProps {
  nodes: PairedNode[];
  activeNode: PairedNode;
  connection?: 'connecting' | 'connected' | 'offline';
  onSwitchNode: (nodeId: string) => void;
  onAddNode: (node: PairedNode) => Promise<void>;
  onForgetNode?: () => Promise<void>;
  open?: boolean;
  onOpenChange?: (open: boolean) => void;
}

export function NodeSwitcher({
  nodes,
  activeNode,
  connection,
  onSwitchNode,
  onAddNode,
  onForgetNode,
  open: controlledOpen,
  onOpenChange,
}: NodeSwitcherProps) {
  const [uncontrolledOpen, setUncontrolledOpen] = useState(false);
  const [addingNode, setAddingNode] = useState(false);
  const [forgetting, setForgetting] = useState(false);
  const [nodeAddress, setNodeAddress] = useState('');
  const [nodeCode, setNodeCode] = useState('');
  const [pairingBusy, setPairingBusy] = useState(false);
  const [pairingError, setPairingError] = useState('');

  const hostOpen = controlledOpen ?? uncontrolledOpen;
  const setHostOpen = (next: boolean) => {
    if (onOpenChange) onOpenChange(next);
    else setUncontrolledOpen(next);
  };

  async function handlePairNode(event: FormEvent) {
    event.preventDefault();
    if (pairingBusy) return;
    setPairingError('');
    setPairingBusy(true);
    try {
      const paired = await pairNode(nodeAddress.trim(), nodeCode.trim());
      await onAddNode(paired);
      setNodeAddress('');
      setNodeCode('');
      setAddingNode(false);
      setHostOpen(false);
    } catch (error) {
      setPairingError(errorText(error));
    } finally {
      setPairingBusy(false);
    }
  }

  const activeHost = (() => {
    try {
      return new URL(activeNode.origin).host;
    } catch {
      return activeNode.origin;
    }
  })();

  return (
    <div className="status-segment">
      <button
        type="button"
        className="status-button"
        aria-expanded={hostOpen}
        title={`Daemon · ${activeHost}`}
        onClick={() => {
          setHostOpen(!hostOpen);
          setAddingNode(false);
          setForgetting(false);
          setPairingError('');
        }}
      >
        <span aria-hidden="true" className="status-dot" data-connected={connection ? connection === 'connected' : true} />
        <span>{activeNode.name}</span>
        {connection && connection !== 'connected' ? <span>· {connection}</span> : null}
      </button>

      <Popover
        open={hostOpen}
        onClose={() => {
          setHostOpen(false);
          setAddingNode(false);
          setForgetting(false);
          setPairingError('');
        }}
        label="Run agents on"
        className="status-popover-host"
      >
        <div className="status-popover-header">
          <strong className="status-popover-title">Run agents on</strong>
        </div>

        <div className="node-list">
          {nodes.map((node) => {
            const host = (() => {
              try {
                return new URL(node.origin).host;
              } catch {
                return node.origin;
              }
            })();
            const isActive = node.id === activeNode.id;
            return (
              <button
                key={node.id}
                type="button"
                className="node-option"
                aria-current={isActive ? 'true' : undefined}
                onClick={() => {
                  if (!isActive) onSwitchNode(node.id);
                  setHostOpen(false);
                }}
              >
                <span className="node-option-text">
                  <span className="node-option-name">{node.name}</span>
                  <span className="node-option-host">{host}</span>
                </span>
                {isActive ? <Check size={14} className="node-option-check" aria-label="Active" /> : null}
              </button>
            );
          })}
        </div>

        <div className="node-divider" />

        {addingNode ? (
          <form className="node-pair-form" onSubmit={(event) => void handlePairNode(event)}>
            <label className="node-pair-field">
              <span>Node address</span>
              <input
                data-ds-raw="inline pair form"
                type="text"
                required
                placeholder="https://vps.tailnet:7420"
                value={nodeAddress}
                onChange={(event) => setNodeAddress(event.target.value)}
              />
            </label>
            <label className="node-pair-field">
              <span>Pairing code</span>
              <input
                data-ds-raw="needs maxLength transform and inline pair form"
                type="text"
                required
                maxLength={6}
                placeholder="ABC123"
                value={nodeCode}
                onChange={(event) => setNodeCode(event.target.value.toUpperCase().replace(/[^A-Z0-9]/g, ''))}
              />
            </label>
            {pairingError ? <p role="alert" className="node-pair-error">{pairingError}</p> : null}
            <div className="node-pair-actions">
              <button type="button" className="secondary-button" onClick={() => { setAddingNode(false); setPairingError(''); }}>
                Cancel
              </button>
              <button type="submit" className="primary-button" disabled={pairingBusy || !nodeAddress.trim() || nodeCode.length !== 6}>
                {pairingBusy ? 'Pairing…' : 'Pair node'}
              </button>
            </div>
          </form>
        ) : (
          <button
            type="button"
            className="node-add-button"
            onClick={() => {
              setAddingNode(true);
              setPairingError('');
            }}
          >
            <Plus size={13} aria-hidden="true" />
            <span>Pair another node</span>
          </button>
        )}
        {onForgetNode && !addingNode && (forgetting ? (
          <div className="node-pair-form">
            <p>Forget {activeNode.name} on this device? This device is signed out; your work on the server stays.</p>
            {pairingError ? <p role="alert" className="node-pair-error">{pairingError}</p> : null}
            <div className="node-pair-actions">
              <Button variant="quiet" size="sm" onClick={() => setForgetting(false)}>Keep</Button>
              <Button variant="danger" size="sm" onClick={() => void onForgetNode().catch((error) => setPairingError(errorText(error)))}>Forget</Button>
            </div>
          </div>
        ) : (
          <button type="button" className="node-add-button" onClick={() => { setForgetting(true); setPairingError(''); }}>
            <Unlink size={13} aria-hidden="true" />
            <span>Forget {activeNode.name}…</span>
          </button>
        ))}
      </Popover>
    </div>
  );
}

/** Bottom edge of the app frame: subscription usage per engine, Local/VPS node switch, needs you. */
export function StatusBar({
  usage,
  engines,
  onRefreshUsage,
  nodes,
  activeNode,
  connection,
  onSwitchNode,
  onAddNode,
  onForgetNode,
  needsCount,
  onOpenNeeds, terminalOpen, terminalCount = 0, onToggleTerminal,
}: StatusBarProps) {
  const [usageOpen, setUsageOpen] = useState(false);
  const [hostOpen, setHostOpen] = useState(false);
  const [expanded, setExpanded] = useState<string | null>(null);
  const [refreshing, setRefreshing] = useState(false);
  const [refreshNotice, setRefreshNotice] = useState('');
  const [nowMs, setNowMs] = useState(() => Date.now());

  useEffect(() => {
    if (!usageOpen) return;
    setNowMs(Date.now());
    const timer = setInterval(() => setNowMs(Date.now()), 30_000);
    return () => clearInterval(timer);
  }, [usageOpen]);

  useEffect(() => {
    if (!usage.length) {
      setExpanded(null);
      return;
    }
    if (expanded === '' || (expanded && usage.some((item) => item.engine_id === expanded))) return;
    const preferred = usage.find((item) => item.state !== 'unavailable') || usage[0];
    setExpanded(preferred?.engine_id || null);
  }, [usage, expanded]);

  async function handleRefresh() {
    if (refreshing) return;
    setRefreshing(true);
    setRefreshNotice('');
    try {
      const notice = await onRefreshUsage();
      setNowMs(Date.now());
      if (notice) setRefreshNotice(notice);
    } finally {
      setRefreshing(false);
    }
  }

  return (
    <footer role="contentinfo" aria-label="Status bar" className="status-bar">
      <div className="status-segment">
        <button
          type="button"
          className="status-button status-usage"
          aria-expanded={usageOpen}
          title="Subscription usage"
          onClick={() => {
            setHostOpen(false);
            setUsageOpen((open) => !open);
          }}
        >
          <span>Used</span>
          {usage.length === 0 ? (
            <span>· —</span>
          ) : (
            usage.map((item) => {
              const reported = item.state !== 'unavailable' && typeof item.percent === 'number';
              const name = engineLabel(item.engine_id, engines);
              return (
                <span key={item.engine_id} className="status-usage-chip" title={reported ? name : `${name}: usage not reported`}>
                  <HarnessIcon id={item.engine_id} />
                  <span className="sr-only">{name}</span>
                  <span className={reported ? undefined : 'status-usage-na'}>{reported ? `${Math.round(item.percent!)}%` : 'n/a'}</span>
                </span>
              );
            })
          )}
        </button>

        <Popover
          open={usageOpen}
          onClose={() => setUsageOpen(false)}
          label="Subscription usage"
          className="status-popover-usage"
        >
          <div className="status-popover-header">
            <span>
              <strong className="status-popover-title">Usage</strong>
              <span className="status-popover-subtitle"> · all agents</span>
            </span>
            <button
              type="button"
              className="icon-button"
              aria-label="Refresh usage"
              title="Refresh usage"
              disabled={refreshing}
              onClick={() => void handleRefresh()}
            >
              <RefreshCw size={12} className={refreshing ? 'animate-spin' : ''} aria-hidden="true" />
            </button>
          </div>

          {refreshNotice ? (
            <p role="status" className="status-popover-notice">{refreshNotice}</p>
          ) : null}

          {usage.length === 0 ? (
            <p className="status-popover-empty">No ready engines.</p>
          ) : (
            usage.map((item) => {
              const id = item.engine_id || '';
              const name = engineLabel(id, engines);
              const unavailable = item.state === 'unavailable' || typeof item.percent !== 'number';
              const pct = typeof item.percent === 'number' ? Math.round(item.percent) : 0;
              const reset = formatReset(item.resets_at, nowMs);
              const windows = unavailable ? [] : item.windows || [];
              const isOpen = expanded === id && windows.length > 0;

              return (
                <div key={id} className="usage-group">
                  <button
                    type="button"
                    aria-expanded={windows.length ? isOpen : undefined}
                    disabled={!windows.length}
                    onClick={() => setExpanded(isOpen ? '' : id)}
                    className="usage-row"
                  >
                    <HarnessIcon id={id} />
                    <span className="usage-identity">
                      <span className="usage-name">{name}</span>
                      {item.plan ? <span className="usage-plan">{item.plan}</span> : null}
                      {item.state === 'stale' ? <span className="usage-plan">stale</span> : null}
                      {windows.length ? <ChevronDown size={11} className="row-chevron" aria-hidden /> : null}
                    </span>
                    {unavailable ? (
                      <span className="usage-unreported">not reported</span>
                    ) : (
                      <>
                        {reset ? <span className="usage-reset">{reset}</span> : null}
                        <span
                          role="img"
                          aria-label={`${pct}% used`}
                          className="usage-bar-track usage-bar-track-sm"
                        >
                          <span className="usage-bar-fill" style={{ width: `${Math.max(pct, 2)}%` }} />
                        </span>
                        <span className="usage-pct">{pct}%</span>
                      </>
                    )}
                  </button>

                  {isOpen ? (
                    <div className="usage-windows">
                      {windows.map((win) => {
                        const winPct = typeof win.percent === 'number' ? Math.round(win.percent) : 0;
                        const winReset = formatReset(win.resets_at, nowMs);
                        return (
                          <div key={win.window} className="usage-window">
                            <div className="usage-window-head">
                              <span className="usage-window-label">
                                <strong>{windowLabel(win.window)}</strong>
                                {winReset ? (
                                  <span className="usage-window-reset"> · resets in {winReset}</span>
                                ) : null}
                              </span>
                              <span className="usage-window-pct">{winPct}%</span>
                            </div>
                            <div
                              role="img"
                              aria-label={`${windowLabel(win.window)} ${winPct}% used`}
                              className="usage-bar-track"
                            >
                              <div className="usage-bar-fill" style={{ width: `${Math.max(winPct, 2)}%` }} />
                            </div>
                          </div>
                        );
                      })}
                    </div>
                  ) : null}
                </div>
              );
            })
          )}
        </Popover>
      </div>

      <NodeSwitcher
        nodes={nodes}
        activeNode={activeNode}
        connection={connection}
        onSwitchNode={onSwitchNode}
        onAddNode={onAddNode}
        onForgetNode={onForgetNode}
        open={hostOpen}
        onOpenChange={(next) => {
          if (next) setUsageOpen(false);
          setHostOpen(next);
        }}
      />

      <span className="flex-1" />

      {needsCount > 0 ? (
        <button
          type="button"
          className="status-button status-needs"
          onClick={onOpenNeeds}
          title="Open what needs you"
          aria-label={`${needsCount} items need you`}
        >
          <AlertCircle size={12} aria-hidden="true" />
          <span>{needsCount} {needsCount === 1 ? 'needs' : 'need'} you</span>
        </button>
      ) : null}
      {onToggleTerminal && <button type="button" className="status-button terminal-toggle"
        aria-label="Toggle terminal" aria-pressed={terminalOpen}
        title={terminalOpen ? 'Hide terminal (⌘J)' : 'Show terminal (⌘J)'}
        onClick={onToggleTerminal}><SquareTerminal size={12} aria-hidden /> Terminal
        {!terminalOpen && terminalCount > 0 && <span className="terminal-count" aria-label={`${terminalCount} open`}>{terminalCount}</span>} <kbd>⌘J</kbd></button>}
    </footer>
  );
}
