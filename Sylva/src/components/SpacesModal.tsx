import { X, Plus } from "lucide-react";
import { Tab } from "../types";
import { DEFAULT_SPACES, SPACE_ACCENT, SPACE_ICONS, faviconUrl } from "../utils";

type SpacesModalProps = {
  spacesView: boolean;
  setSpacesView: (v: boolean) => void;
  activeSpace: string;
  tabs: Tab[];
  switchSpace: (id: string) => void;
};

export function SpacesModal({ spacesView, setSpacesView, activeSpace, tabs, switchSpace }: SpacesModalProps) {
  if (!spacesView) return null;

  return (
    <div className="spaces-overlay" onClick={() => setSpacesView(false)}>
      <div className="spaces-modal" onClick={e => e.stopPropagation()}>
        <div className="spaces-modal-header">
          <span>Spaces</span>
          <button className="neuro-close" onClick={() => setSpacesView(false)}><X size={16} strokeWidth={2} /></button>
        </div>
        <div className="spaces-grid">
          {DEFAULT_SPACES.map(s => {
            const sTabs = tabs.filter(t => t.spaceId === s.id);
            const sAccent = SPACE_ACCENT[s.id];
            return (
              <div key={s.id} className={`space-card ${activeSpace === s.id ? 'active' : ''}`} style={{ '--card-accent': sAccent, background: `linear-gradient(135deg, ${s.gradient[0]}, ${s.gradient[1]})` } as React.CSSProperties} onClick={() => { switchSpace(s.id); setSpacesView(false); }}>
                <div className="space-card-top">
                  <span className="space-card-icon" style={{ color: sAccent }}>{SPACE_ICONS[s.id]}</span>
                  <span className="space-card-name">{s.name}</span>
                  <span className="space-card-count">{sTabs.length}</span>
                </div>
                <div className="space-card-tabs">
                  {sTabs.slice(0, 4).map(t => (
                    <div key={t.id} className="space-card-tab">
                      <img src={faviconUrl(t.url) ?? ''} className="space-card-favicon" alt="" onError={e => { (e.currentTarget as HTMLImageElement).style.display = 'none'; }} />
                      <span>{t.title}</span>
                    </div>
                  ))}
                </div>
                <div className="space-card-footer">
                  <span style={{ color: sAccent, fontSize: 11 }}>{sTabs.length} tab{sTabs.length !== 1 ? 's' : ''}</span>
                  {activeSpace === s.id && <span className="space-card-active-badge">Active</span>}
                </div>
              </div>
            );
          })}
          <div className="space-card space-card-add">
            <Plus size={22} strokeWidth={1.5} />
            <span>New Space</span>
          </div>
        </div>
      </div>
    </div>
  );
}