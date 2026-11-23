import { Sparkles, X } from "lucide-react";
import ReactMarkdown from "react-markdown";

export type OrchestratorEventPayload =
  | { type: "plan"; subtasks: { workspace_id: string; task: string }[]; used_llm: boolean }
  | { type: "dispatched"; workspace_id: string; task: string }
  | { type: "worker_done"; workspace_id: string; summary: string }
  | { type: "merged"; answer: string }
  | { type: "route_to_ui"; target: string }
  | { type: "error"; msg: string };

type OrchestratorPanelProps = {
  request: string;
  events: OrchestratorEventPayload[];
  mergedAnswer: string | null;
  accent: string;
  onClose: () => void;
};

export function OrchestratorPanel({
  request,
  events,
  mergedAnswer,
  accent,
  onClose,
}: OrchestratorPanelProps) {
  if (!request) return null;

  return (
    <div
      style={{
        background: "rgba(18, 19, 26, 0.96)",
        borderBottom: "1px solid rgba(255,255,255,0.1)",
        padding: "12px 16px",
        maxHeight: "240px",
        overflowY: "auto",
        color: "#fff",
      }}
    >
      <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", marginBottom: "8px" }}>
        <div style={{ display: "flex", alignItems: "center", gap: "8px", fontSize: "12px", fontWeight: 600 }}>
          <Sparkles size={14} color={accent} />
          <span>Orchestrator: {request}</span>
        </div>
        <button
          onClick={onClose}
          style={{ background: "transparent", border: "none", color: "rgba(255,255,255,0.5)", cursor: "pointer" }}
        >
          <X size={14} />
        </button>
      </div>

      <div style={{ display: "flex", flexDirection: "column", gap: "4px", fontSize: "11px", color: "rgba(255,255,255,0.72)" }}>
        {events.map((ev, i) => {
          if (ev.type === "plan") {
            return (
              <div key={i}>
                <strong>Plan ({ev.used_llm ? "LLM" : "Rules"}):</strong>{" "}
                {ev.subtasks.map((s) => `[${s.workspace_id}] ${s.task}`).join(" | ")}
              </div>
            );
          }
          if (ev.type === "dispatched") {
            return <div key={i}>Dispatched → <strong>[{ev.workspace_id}]</strong>: {ev.task}</div>;
          }
          if (ev.type === "worker_done") {
            return <div key={i}>Worker Done <strong>[{ev.workspace_id}]</strong></div>;
          }
          if (ev.type === "error") {
            return <div key={i} style={{ color: "#f87171" }}>Error: {ev.msg}</div>;
          }
          return null;
        })}
      </div>

      {mergedAnswer && (
        <div style={{ marginTop: "10px", paddingTop: "10px", borderTop: "1px solid rgba(255,255,255,0.08)", fontSize: "12px" }}>
          <ReactMarkdown>{mergedAnswer}</ReactMarkdown>
        </div>
      )}
    </div>
  );
}

