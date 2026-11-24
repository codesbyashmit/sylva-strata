import { useState, useEffect, useCallback } from "react";
import { invoke } from "@tauri-apps/api/core";
import { SlidersHorizontal, Sparkles, Trash2, Edit3, Check, X } from "lucide-react";

type UserPreference = {
  id: number;
  key: string;
  value: string;
  evidence_ids: number[];
  confidence: number;
  created_at: number;
  enabled: boolean;
  user_edited: boolean;
};

type TaskMetric = {
  id: number;
  session_id: string;
  workspace_id: string;
  corrections_count: number;
  denied_gates: number;
  user_stops: number;
  manual_redos: number;
  ts: number;
};

type PreferencesModalProps = {
  isOpen: boolean;
  onClose: () => void;
  accent: string;
};

export function PreferencesModal({ isOpen, onClose, accent }: PreferencesModalProps) {
  const [prefs, setPrefs] = useState<UserPreference[]>([]);
  const [metrics, setMetrics] = useState<TaskMetric[]>([]);
  const [editingId, setEditingId] = useState<number | null>(null);
  const [editValue, setEditValue] = useState("");
  const [reflecting, setReflecting] = useState(false);

  const loadData = useCallback(async () => {
    try {
      const [p, m] = await Promise.all([
        invoke<UserPreference[]>("preferences_list"),
        invoke<TaskMetric[]>("get_task_metrics", { limit: 15 }),
      ]);
      setPrefs(p);
      setMetrics(m);
    } catch (err) {
      console.error("Failed to load preferences/metrics:", err);
    }
  }, []);

  useEffect(() => {
    if (isOpen) loadData();
  }, [isOpen, loadData]);

  if (!isOpen) return null;

  const handleToggle = async (pref: UserPreference) => {
    await invoke("preference_toggle", { id: pref.id, enabled: !pref.enabled });
    loadData();
  };

  const handleSaveEdit = async (pref: UserPreference) => {
    await invoke("preference_upsert", { key: pref.key, value: editValue });
    setEditingId(null);
    loadData();
  };

  const handleDelete = async (id: number) => {
    await invoke("preference_delete", { id });
    loadData();
  };

  const handleReflect = async () => {
    setReflecting(true);
    try {
      await invoke("reflect_preferences");
      await loadData();
    } catch (err) {
      console.error("Reflection failed:", err);
    } finally {
      setReflecting(false);
    }
  };

  const maxCorrections = Math.max(1, ...metrics.map((m) => m.corrections_count));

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
          width: "660px",
          maxWidth: "92vw",
          maxHeight: "82vh",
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
            <SlidersHorizontal size={16} color={accent} />
            <span>Learned Preferences & Adaptation</span>
          </div>
          <div style={{ display: "flex", alignItems: "center", gap: "8px" }}>
            <button
              onClick={handleReflect}
              disabled={reflecting}
              style={{
                display: "flex",
                alignItems: "center",
                gap: "5px",
                background: accent,
                border: "none",
                color: "#000",
                borderRadius: "6px",
                padding: "5px 10px",
                fontSize: "11px",
                fontWeight: 600,
                cursor: reflecting ? "default" : "pointer",
                opacity: reflecting ? 0.6 : 1,
              }}
            >
              <Sparkles size={12} /> {reflecting ? "Reflecting..." : "Reflect Now"}
            </button>
            <button onClick={onClose} style={{ background: "transparent", border: "none", color: "rgba(255,255,255,0.6)", cursor: "pointer" }}>
              <X size={16} />
            </button>
          </div>
        </div>

        <div style={{ flex: 1, overflowY: "auto", padding: "14px 18px", display: "flex", flexDirection: "column", gap: "16px" }}>
          {/* Corrections Trend Chart */}
          <div style={{ background: "rgba(255,255,255,0.03)", border: "1px solid rgba(255,255,255,0.07)", borderRadius: "10px", padding: "12px" }}>
            <div style={{ fontSize: "11px", textTransform: "uppercase", letterSpacing: "0.08em", color: "rgba(255,255,255,0.5)", marginBottom: "8px" }}>
              Corrections per Task Trend (Denied Gates + Stops + Re-dos)
            </div>
            {metrics.length === 0 ? (
              <div style={{ fontSize: "12px", color: "rgba(255,255,255,0.4)" }}>No task metrics recorded yet.</div>
            ) : (
              <div style={{ display: "flex", alignItems: "flex-end", gap: "6px", height: "64px", paddingTop: "8px" }}>
                {metrics.map((m) => {
                  const pct = Math.max(8, Math.round((m.corrections_count / maxCorrections) * 100));
                  return (
                    <div
                      key={m.id}
                      title={`${m.workspace_id}: ${m.corrections_count} corrections (${m.denied_gates} denied, ${m.user_stops} stops)`}
                      style={{
                        flex: 1,
                        height: `${pct}%`,
                        background: m.corrections_count === 0 ? "#34d399" : accent,
                        borderRadius: "4px 4px 0 0",
                        opacity: 0.85,
                      }}
                    />
                  );
                })}
              </div>
            )}
          </div>

          {/* Learned Preferences List */}
          <div style={{ display: "flex", flexDirection: "column", gap: "8px" }}>
            {prefs.length === 0 && (
              <div style={{ fontSize: "12px", color: "rgba(255,255,255,0.4)", textAlign: "center", padding: "18px 0" }}>
                No preferences learned yet. Run tasks or click "Reflect Now".
              </div>
            )}
            {prefs.map((p) => (
              <div
                key={p.id}
                style={{
                  padding: "10px 12px",
                  borderRadius: "8px",
                  background: "rgba(255,255,255,0.03)",
                  border: "1px solid rgba(255,255,255,0.07)",
                  display: "flex",
                  alignItems: "center",
                  justifyContent: "space-between",
                  gap: "12px",
                  opacity: p.enabled ? 1 : 0.5,
                }}
              >
                <div style={{ flex: 1, minWidth: 0 }}>
                  <div style={{ display: "flex", alignItems: "center", gap: "8px", fontSize: "13px", fontWeight: 600 }}>
                    <span>{p.key}</span>
                    {p.user_edited && (
                      <span style={{ fontSize: "10px", padding: "1px 6px", borderRadius: "999px", background: "rgba(52,211,153,0.15)", color: "#34d399" }}>
                        user edited
                      </span>
                    )}
                    <span style={{ fontSize: "10px", color: "rgba(255,255,255,0.45)" }}>
                      evidence: [{p.evidence_ids.join(", ")}]
                    </span>
                  </div>
                  {editingId === p.id ? (
                    <div style={{ display: "flex", gap: "6px", marginTop: "6px" }}>
                      <input
                        value={editValue}
                        onChange={(e) => setEditValue(e.target.value)}
                        style={{ flex: 1, background: "rgba(255,255,255,0.08)", border: "1px solid rgba(255,255,255,0.2)", borderRadius: "6px", color: "#fff", padding: "4px 8px", fontSize: "12px" }}
                      />
                      <button onClick={() => handleSaveEdit(p)} style={{ background: accent, border: "none", borderRadius: "6px", padding: "4px 8px", color: "#000", cursor: "pointer" }}>
                        <Check size={12} />
                      </button>
                    </div>
                  ) : (
                    <div style={{ fontSize: "12px", color: "rgba(255,255,255,0.75)", marginTop: "2px" }}>
                      Value: <code>{p.value}</code>
                    </div>
                  )}
                </div>

                <div style={{ display: "flex", alignItems: "center", gap: "8px" }}>
                  <input
                    type="checkbox"
                    checked={p.enabled}
                    onChange={() => handleToggle(p)}
                    title={p.enabled ? "Disable preference" : "Enable preference"}
                    style={{ cursor: "pointer" }}
                  />
                  <button
                    onClick={() => { setEditingId(p.id); setEditValue(p.value); }}
                    title="Edit"
                    style={{ background: "transparent", border: "none", color: "rgba(255,255,255,0.6)", cursor: "pointer" }}
                  >
                    <Edit3 size={14} />
                  </button>
                  <button
                    onClick={() => handleDelete(p.id)}
                    title="Delete"
                    style={{ background: "transparent", border: "none", color: "rgba(255,255,255,0.5)", cursor: "pointer" }}
                  >
                    <Trash2 size={14} />
                  </button>
                </div>
              </div>
            ))}
          </div>
        </div>
      </div>
    </div>
  );
}

