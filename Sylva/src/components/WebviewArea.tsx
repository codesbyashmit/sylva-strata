import { X } from "lucide-react";
import { Space, Tab, CognitiveProfile } from "../types";
import { Dashboard } from "./Dashboard";
import { StudyModule } from "./StudyModule";

import { AgentPanel } from "./AgentPanel";
import { OrchestratorPanel, OrchestratorEventPayload } from "./OrchestratorPanel";

type WebviewAreaProps = {
  activeTabId: string | null;
  workspaceId: string;
  splitActive: boolean;
  splitMode: 'study' | 'agent';
  agentTask: string;
  setSplitActive: (v: boolean) => void;
  containerRef: React.RefObject<HTMLDivElement | null>;
  space: Space;
  accent: string;
  urlInput: string;
  setUrlInput: (v: string) => void;
  handleNavigate: (e: React.KeyboardEvent<HTMLInputElement>) => void;
  navigate: (url: string) => void;
  spaceTabs: Tab[];
  profile: CognitiveProfile;
  onWorkspaceAgentStatus?: (workspaceId: string, status: string) => void;
  orchestratorRequest?: string;
  orchestratorEvents?: OrchestratorEventPayload[];
  orchestratorAnswer?: string | null;
  onCloseOrchestrator?: () => void;
};

export function WebviewArea({
  activeTabId, workspaceId, splitActive, splitMode, agentTask, setSplitActive, containerRef, space, accent,
  urlInput, setUrlInput, handleNavigate, navigate, spaceTabs, profile, onWorkspaceAgentStatus,
  orchestratorRequest = "", orchestratorEvents = [], orchestratorAnswer = null, onCloseOrchestrator
}: WebviewAreaProps) {
  return (
    <div className={`webview-area ${splitActive ? 'split' : ''}`}>
      <div ref={containerRef} className="webview-slot" id="webview-container">
        {activeTabId === null && (
          <Dashboard 
            space={space} 
            accent={accent} 
            urlInput={urlInput} 
            setUrlInput={setUrlInput} 
            handleNavigate={handleNavigate} 
            onSiteClick={navigate} 
            tabs={spaceTabs} 
            profile={profile}
          />
        )}
      </div>
      
      {splitActive && (
        <div className="webview-slot split-slot" style={{ display: 'flex', flexDirection: 'column' }}>
          <button className="split-close" onClick={() => setSplitActive(false)} style={{ position: 'absolute', top: 16, right: 16, zIndex: 10, background: 'rgba(0,0,0,0.5)', border: 'none', borderRadius: '50%', padding: 4, cursor: 'pointer', color: '#fff' }}>
            <X size={14} />
          </button>
          {orchestratorRequest && onCloseOrchestrator && (
            <OrchestratorPanel
              request={orchestratorRequest}
              events={orchestratorEvents}
              mergedAnswer={orchestratorAnswer}
              accent={accent}
              onClose={onCloseOrchestrator}
            />
          )}
          <div style={{ flex: 1, minHeight: 0 }}>
            {splitMode === 'study' ? (
              <StudyModule profile={profile} accent={accent} activeTabId={activeTabId} />
            ) : (
              <AgentPanel
                activeTabId={activeTabId}
                workspaceId={workspaceId}
                workspaceTabIds={spaceTabs.map(t => t.id)}
                task={agentTask}
                accent={accent}
                onStatusChange={onWorkspaceAgentStatus}
              />
            )}
          </div>
        </div>
      )}
    </div>
  );
}