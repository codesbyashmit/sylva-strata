import { Search, Clock, Globe, Sparkles } from "lucide-react";
import { Tab } from "../types";
import { faviconUrl, cleanUrl } from "../utils";

type CommandBarProps = {
  cmdOpen: boolean;
  setCmdOpen: (v: boolean) => void;
  cmdRef: React.RefObject<HTMLInputElement | null>;
  cmdQuery: string;
  setCmdQuery: (v: string) => void;
  handleCmdSubmit: (e: React.KeyboardEvent<HTMLInputElement>) => void;
  tabs: Tab[];
  switchTab: (id: string) => void;
  navigate: (url: string) => void;
  onOrchestrate?: (request: string) => void;
};

export function CommandBar({ 
  cmdOpen, setCmdOpen, cmdRef, cmdQuery, setCmdQuery, handleCmdSubmit, tabs, switchTab, navigate, onOrchestrate 
}: CommandBarProps) {
  
  if (!cmdOpen) return null;

  return (
    <div className="cmd-overlay" onClick={() => setCmdOpen(false)}>
      <div className="cmd-modal" onClick={e => e.stopPropagation()}>
        <div className="cmd-input-row">
          <Search size={16} strokeWidth={1.5} className="cmd-icon" />
                    <input 
            ref={cmdRef} 
            autoFocus 
            className="cmd-input" 
            value={cmdQuery} 
            onChange={e => setCmdQuery(e.target.value)} 
            onKeyDown={handleCmdSubmit} 
            placeholder="Search the web, open a tab, run a command…" 
          />
          
          <kbd className="cmd-esc" onClick={() => setCmdOpen(false)}>ESC</kbd>
        </div>
        
        <div className="cmd-suggestions">
          {cmdQuery === '' ? (
            <>
              {tabs.length > 0 && (
                <>
                  <div className="cmd-section-label"><Clock size={10} strokeWidth={2} /><span>RECENT TABS</span></div>
                  {tabs.slice(-6).reverse().map(tab => (
                    <div key={tab.id} className="cmd-item" onClick={() => { switchTab(tab.id); setCmdOpen(false); setCmdQuery(''); }}>
                      <img src={faviconUrl(tab.url) ?? ''} className="cmd-favicon" alt="" onError={e => { (e.currentTarget as HTMLImageElement).style.display = 'none'; }} />
                      <span className="cmd-item-title">{tab.title}</span>
                      <span className="cmd-item-url">{cleanUrl(tab.url)}</span>
                    </div>
                  ))}
                </>
              )}
              {tabs.length === 0 && <div className="cmd-empty">No tabs yet — type to search the web</div>}
            </>
          ) : (
            <>
              {onOrchestrate && (
                <div className="cmd-item" onClick={() => { onOrchestrate(cmdQuery); setCmdOpen(false); setCmdQuery(''); }}>
                  <Sparkles size={14} className="cmd-item-icon" />
                  <span className="cmd-item-title">Ask Orchestrator: <strong>{cmdQuery}</strong></span>
                  <span className="cmd-item-url">Multi-workspace</span>
                </div>
              )}
              <div className="cmd-item cmd-item-search" onClick={() => { navigate(`http://127.0.0.1:8000/?q=${encodeURIComponent(cmdQuery)}`); setCmdOpen(false); setCmdQuery(''); }}>
                <Search size={14} strokeWidth={1.5} className="cmd-favicon-icon" />
                <span className="cmd-item-title">Search "{cmdQuery}"</span>
                <span className="cmd-item-url">strata engine</span>
              </div>
              {cmdQuery.includes('.') && !cmdQuery.includes(' ') && (
                <div className="cmd-item" onClick={() => { navigate(cmdQuery); setCmdOpen(false); setCmdQuery(''); }}>
                  <Globe size={14} strokeWidth={1.5} className="cmd-favicon-icon" />
                  <span className="cmd-item-title">Go to {cmdQuery}</span>
                  <span className="cmd-item-url">Navigate</span>
                </div>
              )}
            </>
          )}
        </div>
      </div>
    </div>
  );
}