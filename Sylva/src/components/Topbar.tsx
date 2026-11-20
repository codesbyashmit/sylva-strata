import { PanelLeft, ArrowLeft, ArrowRight, RotateCw, Shield, X, Command, Ghost, MoreHorizontal } from "lucide-react";
import { invoke } from "@tauri-apps/api/core";

type TopbarProps = {
  activeTabId: string | null;
  setSidebarOpen: React.Dispatch<React.SetStateAction<boolean>>;
  urlFocused: boolean;
  setUrlFocused: (v: boolean) => void;
  urlRef: React.RefObject<HTMLInputElement | null>;
  urlInput: string;
  setUrlInput: (v: string) => void;
  handleNavigate: (e: React.KeyboardEvent<HTMLInputElement>) => void;
  setCmdOpen: (v: boolean) => void;
  engineStatus: string;
  runNeuroEngine: () => void;
};

export function Topbar({
  activeTabId, setSidebarOpen, urlFocused, setUrlFocused, urlRef, urlInput,
  setUrlInput, handleNavigate, setCmdOpen, engineStatus, runNeuroEngine
}: TopbarProps) {
  return (
    <div className="toolbar" data-tauri-drag-region>
      <div className="toolbar-left no-drag">
        <button className="toolbar-btn" onClick={() => setSidebarOpen(p => !p)} title="Toggle Sidebar"><PanelLeft size={16} strokeWidth={1.5} /></button>
        <button className="toolbar-btn" onClick={() => activeTabId && invoke('go_back', { tabId: activeTabId })}><ArrowLeft size={16} strokeWidth={1.5} /></button>
        <button className="toolbar-btn" onClick={() => activeTabId && invoke('go_forward', { tabId: activeTabId })}><ArrowRight size={16} strokeWidth={1.5} /></button>
        <button className="toolbar-btn reload" onClick={() => activeTabId && invoke('reload_tab', { tabId: activeTabId })}><RotateCw size={15} strokeWidth={1.5} /></button>
      </div>
      
      <div className={`url-bar-wrap ${urlFocused ? 'focused' : ''}`}>
        <Shield size={13} strokeWidth={1.5} className="url-shield" />
        <input ref={urlRef} className="url-input no-drag" value={urlInput} onChange={e => setUrlInput(e.target.value)} onKeyDown={handleNavigate} onFocus={() => setUrlFocused(true)} onBlur={() => setUrlFocused(false)} placeholder="Search or enter address…" spellCheck={false} />
        {urlFocused && urlInput && <button className="url-clear" onMouseDown={e => { e.preventDefault(); setUrlInput(''); }}><X size={12} strokeWidth={2.5} /></button>}
      </div>
      
      <div className="toolbar-right no-drag">
        <button className="toolbar-btn cmd-btn" onClick={() => setCmdOpen(true)} title="Command Bar (⌘K)"><Command size={15} strokeWidth={1.5} /></button>
        <button className={`toolbar-btn ghost-toolbar-btn ${engineStatus !== 'idle' ? 'active' : ''}`} onClick={runNeuroEngine} disabled={!activeTabId || engineStatus !== 'idle'} title="Neuro Engine"><Ghost size={16} strokeWidth={1.5} /></button>
        <button className="toolbar-btn" title="More"><MoreHorizontal size={16} strokeWidth={1.5} /></button>
      </div>
    </div>
  );
}