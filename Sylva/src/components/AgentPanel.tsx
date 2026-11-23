import { useState, useEffect, useRef } from "react";
import { invoke, Channel } from "@tauri-apps/api/core";
import { BrainCircuit, CheckCircle2, Square, ShieldAlert } from "lucide-react";

type AgentPanelProps = {
  activeTabId: string | null;
  workspaceId: string;
  workspaceTabIds: string[];
  task: string;
  accent: string;
  onStatusChange?: (workspaceId: string, status: string) => void;
};

type ToolPayload = {
  name: string;
  url?: string;
  id?: number;
  text?: string;
  direction?: string;
  summary?: string;
  question?: string;
};

type AgentEvent =
  | { type: 'step'; n: number; thought: string; tool: ToolPayload }
  | { type: 'observation'; summary: string }
  | { type: 'gate_request'; id: string; tool: ToolPayload; reason: string }
  | { type: 'notice'; msg: string }
  | { type: 'error'; msg: string }
  | { type: 'done'; summary: string }
  | { type: 'cancelled' };

type PendingGate = {
  id: string;
  tool: ToolPayload;
  reason: string;
};

export function AgentPanel({ activeTabId, workspaceId, workspaceTabIds, task, accent, onStatusChange }: AgentPanelProps) {
  const [logs, setLogs] = useState<string[]>([]);
  const [status, setStatus] = useState<'running' | 'confirming' | 'done' | 'stopped' | 'error'>('running');
  const [pendingGate, setPendingGate] = useState<PendingGate | null>(null);
  const sessionIdRef = useRef<string | null>(null);

  const addLog = (msg: string) => setLogs(prev => [...prev, msg]);

  const handleStop = async () => {
    const sid = sessionIdRef.current;
    if (!sid) return;
    try {
      await invoke('agent_stop', { sessionId: sid });
      setStatus('stopped');
      setPendingGate(null);
      addLog("Stop requested.");
    } catch (err: any) {
      addLog(`Stop failed: ${err?.message || String(err)}`);
    }
  };

  const handleConfirm = async (approve: boolean) => {
    if (!pendingGate) return;
    const gateId = pendingGate.id;
    setPendingGate(null);
    setStatus('running');
    try {
      await invoke('agent_confirm', { id: gateId, approve });
      addLog(approve ? "Action confirmed by user." : "Action denied by user.");
    } catch (err: any) {
      addLog(`Confirmation failed: ${err?.message || String(err)}`);
    }
  };

  useEffect(() => {
    if (!activeTabId || !task) return;

    setLogs([`Starting Rust agent runtime for: "${task}"...`]);
    setStatus('running');
    onStatusChange?.(workspaceId, 'running');
    setPendingGate(null);
    sessionIdRef.current = null;

    let unmounted = false;

    const onEvent = new Channel<AgentEvent>();
    onEvent.onmessage = (event) => {
      if (unmounted) return;
      switch (event.type) {
        case 'observation':
          addLog(`Observed: ${event.summary}`);
          break;
        case 'step':
          setStatus('running');
          onStatusChange?.(workspaceId, 'running');
          addLog(`Step ${event.n}: ${event.thought} -> ${event.tool.name}`);
          break;
        case 'gate_request':
          setStatus('confirming');
          onStatusChange?.(workspaceId, 'waiting_confirm');
          setPendingGate({ id: event.id, tool: event.tool, reason: event.reason });
          addLog(`Confirmation required: ${event.reason}`);
          break;
        case 'notice':
          addLog(`Notice: ${event.msg}`);
          break;
        case 'error':
          setStatus('error');
          onStatusChange?.(workspaceId, 'error');
          addLog(`Error: ${event.msg}`);
          break;
        case 'done':
          setStatus('done');
          onStatusChange?.(workspaceId, 'done');
          setPendingGate(null);
          addLog(`Done: ${event.summary}`);
          break;
        case 'cancelled':
          setStatus('stopped');
          onStatusChange?.(workspaceId, 'cancelled');
          setPendingGate(null);
          addLog("Agent cancelled.");
          break;
      }
    };

    invoke<string>('agent_start', {
      workspaceId,
      tabId: activeTabId,
      workspaceTabIds,
      goal: task,
      onEvent,
    })
      .then((sid) => {
        if (unmounted) {
          invoke('agent_stop', { sessionId: sid }).catch(() => {});
        } else {
          sessionIdRef.current = sid;
        }
      })
      .catch((err: any) => {
        if (!unmounted) {
          setStatus('error');
          addLog(`Failed to start agent: ${err?.message || String(err)}`);
        }
      });

    return () => {
      unmounted = true;
      if (sessionIdRef.current) {
        invoke('agent_stop', { sessionId: sessionIdRef.current }).catch(() => {});
      }
    };
  }, [activeTabId, task]);

  const isRunning = status === 'running' || status === 'confirming';

  return (
    <div className="study-module" style={{ height: '100%', display: 'flex', flexDirection: 'column', background: 'rgba(15,15,15,0.95)' }}>
      <div className="study-header" style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: '8px', padding: '16px', borderBottom: '1px solid rgba(255,255,255,0.1)' }}>
        <div style={{ display: 'flex', alignItems: 'center', gap: '8px' }}>
          <BrainCircuit size={18} color={accent} className={status === 'running' ? 'pulse' : ''} />
          <h3 style={{ margin: 0, fontSize: '14px', fontWeight: 600, color: '#fff' }}>Agent Workflow</h3>
        </div>
        {isRunning && (
          <button
            onClick={handleStop}
            style={{
              display: 'flex',
              alignItems: 'center',
              gap: '4px',
              background: 'rgba(239,68,68,0.15)',
              border: '1px solid rgba(239,68,68,0.4)',
              color: '#f87171',
              borderRadius: '6px',
              padding: '4px 10px',
              fontSize: '12px',
              cursor: 'pointer'
            }}
          >
            <Square size={12} /> Stop
          </button>
        )}
      </div>

      <div style={{ padding: '16px', flex: 1, overflowY: 'auto', display: 'flex', flexDirection: 'column', gap: '12px' }}>
        <div style={{ fontSize: '12px', color: 'rgba(255,255,255,0.6)' }}>
          <strong>Goal:</strong> {task}
        </div>

        {pendingGate && (
          <div style={{
            padding: '12px',
            borderRadius: '8px',
            background: 'rgba(245,158,11,0.1)',
            border: '1px solid rgba(245,158,11,0.4)',
            display: 'flex',
            flexDirection: 'column',
            gap: '8px'
          }}>
            <div style={{ display: 'flex', alignItems: 'center', gap: '6px', color: '#fbbf24', fontSize: '12px', fontWeight: 600 }}>
              <ShieldAlert size={14} /> Confirmation Required
            </div>
            <div style={{ fontSize: '12px', color: 'rgba(255,255,255,0.85)' }}>{pendingGate.reason}</div>
            <div style={{ display: 'flex', gap: '8px', justifyContent: 'flex-end' }}>
              <button
                onClick={() => handleConfirm(false)}
                style={{ background: 'transparent', border: '1px solid rgba(255,255,255,0.2)', color: '#fff', padding: '4px 10px', borderRadius: '6px', fontSize: '12px', cursor: 'pointer' }}
              >
                Deny
              </button>
              <button
                onClick={() => handleConfirm(true)}
                style={{ background: accent, border: 'none', color: '#000', padding: '4px 10px', borderRadius: '6px', fontSize: '12px', fontWeight: 600, cursor: 'pointer' }}
              >
                Confirm
              </button>
            </div>
          </div>
        )}

        <div style={{ display: 'flex', flexDirection: 'column', gap: '8px' }}>
          {logs.map((log, i) => (
            <div key={i} style={{ display: 'flex', gap: '8px', fontSize: '12px', color: 'rgba(255,255,255,0.8)' }}>
              <CheckCircle2 size={14} color={accent} style={{ flexShrink: 0, marginTop: '2px' }} />
              <span>{log}</span>
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}
