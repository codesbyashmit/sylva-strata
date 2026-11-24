import { useState, useEffect, useCallback } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Database, Search, Trash2, X } from "lucide-react";

type MemoryHit = {
  id: number;
  url: string;
  title: string;
  domain: string;
  workspace_id: string;
  visited_at: number;
  snippet: string;
  summary: string;
  from_memory: boolean;
};

type MemoryModalProps = {
  isOpen: boolean;
  onClose: () => void;
  activeSpace: string;
  accent: string;
  onOpenUrl: (url: string) => void;
};

export function MemoryModal({ isOpen, onClose, activeSpace, accent, onOpenUrl }: MemoryModalProps) {
  const [query, setQuery] = useState("");
  const [hits, setHits] = useState<MemoryHit[]>([]);
  const [loading, setLoading] = useState(false);

  const loadHits = useCallback(async (q: string) => {
    setLoading(true);
    try {
      const res = await invoke<MemoryHit[]>("memory_search", {
        query: q,
        workspaceId: activeSpace,
        limit: 30,
      });
      setHits(res);
    } catch (err) {
      console.error("memory_search failed:", err);
    } finally {
      setLoading(false);
    }
  }, [activeSpace]);

  useEffect(() => {
    if (isOpen) {
      loadHits(query);
    }
  }, [isOpen, loadHits]);

  if (!isOpen) return null;

  const handleDeleteId = async (id: number) => {
    await invoke("memory_forget", { kind: "id", value: String(id) });
    loadHits(query);
  };

  const handleClearAll = async () => {
    await invoke("memory_forget", { kind: "all", value: null });
    setHits([]);
  };

  return (
    <div
      className="cmd-overlay"
      onClick={onClose}
      style={{
        position: "fixed",
        inset: 0,
        background: "rgba(0,0,0,0.65)",
        backdropFilter: "blur(8px)",
        zIndex: 1000,
        display: "flex",
        alignItems: "center",
        justifyContent: "center",
      }}
    >
      <div
        onClick={(e) => e.stopPropagation()}
        style={{
          width: "640px",
          maxWidth: "90vw",
          maxHeight: "80vh",
          background: "#111216",
          border: "1px solid rgba(255,255,255,0.12)",
          borderRadius: "14px",
          display: "flex",
          flexDirection: "column",
          overflow: "hidden",
          color: "#fff",
        }}
      >
        <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", padding: "14px 18px", borderBottom: "1px solid rgba(255,255,255,0.08)" }}>
          <div style={{ display: "flex", alignItems: "center", gap: "8px", fontSize: "14px", fontWeight: 600 }}>
            <Database size={16} color={accent} />
            <span>Workspace Memory ({activeSpace})</span>
          </div>
          <div style={{ display: "flex", alignItems: "center", gap: "8px" }}>
            <button
              onClick={handleClearAll}
              style={{ background: "rgba(239,68,68,0.12)", border: "1px solid rgba(239,68,68,0.3)", color: "#f87171", borderRadius: "6px", padding: "4px 8px", fontSize: "11px", cursor: "pointer" }}
            >
              Clear All
            </button>
            <button onClick={onClose} style={{ background: "transparent", border: "none", color: "rgba(255,255,255,0.6)", cursor: "pointer" }}>
              <X size={16} />
            </button>
          </div>
        </div>

        <div style={{ padding: "12px 18px", borderBottom: "1px solid rgba(255,255,255,0.06)", display: "flex", gap: "8px" }}>
          <div style={{ flex: 1, display: "flex", alignItems: "center", gap: "8px", background: "rgba(255,255,255,0.05)", borderRadius: "8px", padding: "6px 10px" }}>
            <Search size={14} color="rgba(255,255,255,0.4)" />
            <input
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              onKeyDown={(e) => { if (e.key === "Enter") loadHits(query); }}
              placeholder="Search visited pages..."
              style={{ flex: 1, background: "transparent", border: "none", outline: "none", color: "#fff", fontSize: "13px" }}
            />
          </div>
          <button
            onClick={() => loadHits(query)}
            style={{ background: accent, border: "none", color: "#000", borderRadius: "8px", padding: "6px 14px", fontSize: "12px", fontWeight: 600, cursor: "pointer" }}
          >
            Search
          </button>
        </div>

        <div style={{ flex: 1, overflowY: "auto", padding: "12px 18px", display: "flex", flexDirection: "column", gap: "10px" }}>
          {loading && <div style={{ fontSize: "12px", color: "rgba(255,255,255,0.5)" }}>Searching memory...</div>}
          {!loading && hits.length === 0 && (
            <div style={{ fontSize: "12px", color: "rgba(255,255,255,0.4)", padding: "24px 0", textAlign: "center" }}>
              No memory entries found for this workspace.
            </div>
          )}
          {hits.map((h) => (
            <div
              key={h.id}
              style={{
                padding: "10px 12px",
                borderRadius: "8px",
                background: "rgba(255,255,255,0.03)",
                border: "1px solid rgba(255,255,255,0.07)",
                display: "flex",
                justifyContent: "space-between",
                gap: "12px",
              }}
            >
              <div style={{ flex: 1, minWidth: 0 }}>
                <div style={{ display: "flex", alignItems: "center", gap: "8px", marginBottom: "4px" }}>
                  <button
                    onClick={() => { onOpenUrl(h.url); onClose(); }}
                    style={{ background: "transparent", border: "none", padding: 0, color: "#fff", fontSize: "13px", fontWeight: 600, cursor: "pointer", textAlign: "left", overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}
                  >
                    {h.title}
                  </button>
                  {h.from_memory && (
                    <span style={{ fontSize: "10px", padding: "1px 6px", borderRadius: "999px", background: "rgba(110,168,254,0.18)", color: accent, flexShrink: 0 }}>
                      from memory
                    </span>
                  )}
                </div>
                <div style={{ fontSize: "11px", color: "rgba(255,255,255,0.45)", marginBottom: "4px", overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                  {h.url}
                </div>
                <div style={{ fontSize: "12px", color: "rgba(255,255,255,0.72)" }}>{h.snippet}</div>
              </div>
              <button
                onClick={() => handleDeleteId(h.id)}
                title="Forget entry"
                style={{ background: "transparent", border: "none", color: "rgba(255,255,255,0.45)", cursor: "pointer", alignSelf: "flex-start" }}
              >
                <Trash2 size={14} />
              </button>
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}

