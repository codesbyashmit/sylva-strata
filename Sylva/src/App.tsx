'use client';
import { invoke, Channel } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useState, useEffect, useRef, useCallback } from "react";
import './App.css';
import './Sylva.css';
import './EclipseTheme.css';
import { Tab, FolderItem, CognitiveProfile } from "./types";
import { DEFAULT_SPACES, SPACE_ACCENT, cleanUrl } from "./utils";
import { CommandBar } from "./components/CommandBar";
import { SpacesModal } from "./components/SpacesModal";
import { MemoryModal } from "./components/MemoryModal";
import { PreferencesModal } from "./components/PreferencesModal";
import { OrchestratorEventPayload } from "./components/OrchestratorPanel";
import { WebviewArea } from "./components/WebviewArea";
import { NeuroPanel } from "./components/NeuroPanel";
import { Sidebar, MiniDock } from "./components/Sidebar";
import { formatUrl } from './utils'; 
import { Topbar } from "./components/Topbar";

export default function App() {
  const [tabs, setTabs] = useState<Tab[]>([]);
  const [folders, setFolders] = useState<FolderItem[]>([]);
  const [profile, setProfile] = useState<CognitiveProfile>('general');
  const [activeTabId, setActiveTabId] = useState<string | null>(null);
  const [activeSpace, setActiveSpace] = useState<string>('personal');
  const [urlInput, setUrlInput] = useState('');
  const [urlFocused, setUrlFocused] = useState(false);
  const [sidebarOpen, setSidebarOpen] = useState(true);
  const [cmdOpen, setCmdOpen] = useState(false);
  const [cmdQuery, setCmdQuery] = useState('');
  const [spacesView, setSpacesView] = useState(false);
  const [memoryView, setMemoryView] = useState(false);
  const [preferencesView, setPreferencesView] = useState(false);
  const [workspaceAgentStatus, setWorkspaceAgentStatus] = useState<Record<string, string>>({});
  const [orchestratorRequest, setOrchestratorRequest] = useState('');
  const [orchestratorEvents, setOrchestratorEvents] = useState<OrchestratorEventPayload[]>([]);
  const [orchestratorAnswer, setOrchestratorAnswer] = useState<string | null>(null);
  const [splitActive, setSplitActive] = useState(false);
  const [splitMode, setSplitMode] = useState<'study' | 'agent'>('study');
  const [agentTask, setAgentTask] = useState('');
  const [neuroReport, setNeuroReport] = useState<string | null>(null);
  const [isThinking, setIsThinking] = useState(false);
  const [engineStatus, setEngineStatus] = useState<'idle' | 'extracting' | 'thinking' | 'streaming' | 'confirming'>('idle');
  const containerRef = useRef<HTMLDivElement>(null);
  const cmdRef = useRef<HTMLInputElement | null>(null);
  const urlRef = useRef<HTMLInputElement | null>(null);
  const space = DEFAULT_SPACES.find(s => s.id === activeSpace) ?? DEFAULT_SPACES[0];
  const accent = SPACE_ACCENT[activeSpace] ?? '#6ea8fe';
  const spaceTabs = tabs.filter(t => t.spaceId === activeSpace);
  const pinnedTabs = spaceTabs.filter(t => t.status === 'pinned' && !t.folderId);
  const regularTabs = spaceTabs.filter(t => t.status === 'today');
  const spaceFolders = folders.filter(f => f.spaceId === activeSpace);
  const statusLabel: Record<string, string> = { idle: 'NEURO ENGINE', extracting: 'READING...', thinking: 'ANALYZING...', streaming: 'STREAMING' };

  useEffect(() => {
    const handleGlobalShortcuts = (e: KeyboardEvent) => {
      const isMod = e.metaKey || e.ctrlKey;
      const isAlt = e.altKey;

      if (isMod && e.key.toLowerCase() === 's' && !e.shiftKey) { e.preventDefault(); setSidebarOpen(prev => !prev); }
      if (isMod && e.key.toLowerCase() === 't') { e.preventDefault(); setCmdOpen(true); }
      if (isMod && e.key.toLowerCase() === 'w') { e.preventDefault(); if (activeTabId) closeTab(new MouseEvent('click') as any, activeTabId); }
      if (isMod && e.key.toLowerCase() === 'l') { e.preventDefault(); urlRef.current?.focus(); urlRef.current?.select(); }
      
      if (isAlt && /^[1-9]$/.test(e.key)) {
        const index = parseInt(e.key) - 1;
        if (DEFAULT_SPACES[index]) { e.preventDefault(); switchSpace(DEFAULT_SPACES[index].id); }
      }

      if (isMod && /^[1-9]$/.test(e.key)) {
        const index = parseInt(e.key) - 1;
        if (spaceTabs[index]) { e.preventDefault(); switchTab(spaceTabs[index].id); }
      }

      if (isMod && e.shiftKey && e.key.toLowerCase() === 's') { e.preventDefault(); setSplitActive(prev => !prev); }
      if (e.key === 'Escape') { setCmdOpen(false); setSpacesView(false); }
    };

    window.addEventListener('keydown', handleGlobalShortcuts, { capture: true });
    return () => window.removeEventListener('keydown', handleGlobalShortcuts, { capture: true });
  }, [activeTabId, activeSpace, tabs, sidebarOpen, spaceTabs]);

  useEffect(() => {
    const unlisten = listen('browser-shortcut', (event) => {
      const shortcut = event.payload as string;

      if (shortcut === 'new-tab') setCmdOpen(true);
      else if (shortcut === 'close-tab' && activeTabId) closeTab(new MouseEvent('click') as any, activeTabId);
      else if (shortcut === 'toggle-sidebar') setSidebarOpen(prev => !prev);
      else if (shortcut === 'toggle-split') setSplitActive(prev => !prev);
      else if (shortcut === 'focus-url') { urlRef.current?.focus(); urlRef.current?.select(); }
      else if (shortcut.startsWith('space-')) {
        const index = parseInt(shortcut.replace('space-', '')) - 1;
        if (DEFAULT_SPACES[index]) switchSpace(DEFAULT_SPACES[index].id);
      }
      else if (shortcut.startsWith('tab-')) {
        const index = parseInt(shortcut.replace('tab-', '')) - 1;
        if (spaceTabs[index]) switchTab(spaceTabs[index].id);
      }
    });

    return () => {
      unlisten.then(f => f());
    };
  }, [activeTabId, activeSpace, tabs, sidebarOpen, spaceTabs]);
  useEffect(() => {
    if (!activeTabId) return;
    
    const syncUrl = async () => {
      try {
        const currentUrl = await invoke<string>('get_webview_url', { tabId: activeTabId });
        
        setTabs(prev => {
          const tab = prev.find(t => t.id === activeTabId);
          if (tab && tab.url !== currentUrl) {
            return prev.map(t => 
              t.id === activeTabId ? { ...t, url: currentUrl, title: cleanUrl(currentUrl) } : t
            );
          }
          return prev;
        });
        if (!urlFocused) {
          setUrlInput(prev => prev !== currentUrl ? currentUrl : prev);
        }
      } catch (e) {
      }
    };
    const interval = setInterval(syncUrl, 500);
        return () => clearInterval(interval);
  }, [activeTabId, urlFocused]); 
  useEffect(() => {
    if (!activeTabId) return;

    if (cmdOpen) {
      invoke('hide_tab', { tabId: activeTabId }).catch(console.error);
    } else {
      invoke('show_tab', { tabId: activeTabId }).catch(console.error);
    }
  }, [cmdOpen, activeTabId]);

  useEffect(() => {
    if (cmdOpen) {
      setTimeout(() => {
        cmdRef.current?.focus();
        cmdRef.current?.select();
      }, 50); 
    }
  }, [cmdOpen]);
  
  useEffect(() => {
    if (!activeTabId || !containerRef.current) return;
    const ro = new ResizeObserver(() => {
      const r = containerRef.current?.getBoundingClientRect();
      if (r) {
        invoke('update_tab_bounds', { tabId: activeTabId, x: r.x, y: r.y, width: r.width, height: r.height });
      }
    });
    ro.observe(containerRef.current);
    return () => ro.disconnect();
  }, [activeTabId, neuroReport, isThinking, sidebarOpen, splitActive]);

  const navigate = useCallback(async (rawUrl: string) => {
    const url = formatUrl(rawUrl);
    if (!url) return;
    
    const rect = containerRef.current?.getBoundingClientRect();
    if (!rect) return;

    const newTabId = `tab-${Date.now()}`;
    
    const fallbackTitle = rawUrl.trim().includes(' ') || !rawUrl.includes('.') 
      ? rawUrl.trim() 
      : cleanUrl(url);

    const tab: Tab = { 
      id: newTabId, 
      url, 
      title: fallbackTitle, 
      spaceId: activeSpace, 
      status: 'today', 
      lastAccessed: Date.now(),
      order: tabs.length
    };

    if (activeTabId) await invoke('hide_tab', { tabId: activeTabId });
    try {
      await invoke('create_tab', { tabId: newTabId, url, x: rect.x, y: rect.y, width: rect.width, height: rect.height });
      setTabs(prev => [...prev, tab]);
      setActiveTabId(newTabId);
      setUrlInput(url);
      return newTabId;
    } catch (err) { console.error('Failed to spawn tab:', err); return null; }
  }, [activeTabId, activeSpace, tabs.length]);

  useEffect(() => {
    const unlistenAgent = listen('agent-task', async (event) => {
      const { url, task } = event.payload as { url: string, task: string };
      const newTabId = await navigate(url);
      if (newTabId) {
          setAgentTask(task);
          setSplitMode('agent');
          setSplitActive(true);
      }
    });
    return () => {
      unlistenAgent.then(f => f());
    };
  }, [navigate]);

  const handleNavigate = async (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (e.key !== 'Enter') return;
    setCmdOpen(false);
    await navigate(urlInput);
  };

  const handleCmdSubmit = async (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (e.key !== 'Enter') return;
    const q = cmdQuery.trim();
    if (!q) return;
    setCmdOpen(false);
    setCmdQuery('');
    
    await navigate(q);
  };

  const switchTab = async (tabId: string) => {
    if (activeTabId === tabId) return;
    if (activeTabId) await invoke('hide_tab', { tabId: activeTabId });
    setActiveTabId(tabId);
    await invoke('show_tab', { tabId });
    const t = tabs.find(tab => tab.id === tabId);
    if (t) {
      setUrlInput(t.url);
      setTabs(prev => prev.map(tab => tab.id === tabId ? { ...tab, lastAccessed: Date.now() } : tab));
    }
  };

  const closeTab = async (e: React.MouseEvent, tabId: string) => {
    e.stopPropagation();
    await invoke('destroy_tab', { tabId });
    const remaining = tabs.filter(t => t.id !== tabId);
    setTabs(remaining);
    if (activeTabId === tabId) {
      const next = remaining.length > 0 ? remaining[remaining.length - 1] : null;
      setActiveTabId(next ? next.id : null);
      if (next) { await invoke('show_tab', { tabId: next.id }); setUrlInput(next.url); } 
      else { setUrlInput(''); }
    }
  };

  const pinTab = (tabId: string) => {
    setTabs(prev => prev.map(t => t.id === tabId ? { ...t, status: t.status === 'pinned' ? 'today' : 'pinned' } : t));
  };

  const toggleFolder = (folderId: string) => setFolders(prev => prev.map(f => f.id === folderId ? { ...f, isOpen: !f.isOpen } : f));
  const addFolder = () => { const id = `folder-${Date.now()}`; setFolders(prev => [...prev, { id, name: 'New Folder', spaceId: activeSpace, isOpen: true }]); };
  const switchSpace = async (spaceId: string) => {
    if (activeTabId) { await invoke('hide_tab', { tabId: activeTabId }); setActiveTabId(null); }
    setActiveSpace(spaceId); setUrlInput('');
  };
  
  const renameFolder = (folderId: string, newName: string) => {
    setFolders(prev => prev.map(f => f.id === folderId ? { ...f, name: newName } : f));
  };
  const deleteFolder = (folderId: string) => {
    setFolders(prev => prev.filter(f => f.id !== folderId));
    setTabs(prev => prev.map(t => t.folderId === folderId ? { ...t, folderId: undefined } : t));
  };
  
  const runNeuroEngine = async () => {
    if (!activeTabId) return;
    setNeuroReport(''); setIsThinking(true); setEngineStatus('extracting');
    
    // Simulate reasoning steps before confirmation
    setTimeout(() => {
      setIsThinking(false);
      setEngineStatus('confirming');
    }, 1500);
  };

  const confirmNeuroEngine = async () => {
    if (!activeTabId) return;
    setIsThinking(true); setEngineStatus('thinking');
    try {
      let pageContent: string;
      try { pageContent = await invoke<string>('extract_page_content', { tabId: activeTabId }); } 
      catch { const currentTab = tabs.find(t => t.id === activeTabId); pageContent = `Page URL: ${currentTab?.url ?? 'unknown'}`; }
      if (!pageContent || pageContent.trim().length < 50) {
        setNeuroReport('Not enough content found on this page to analyze.'); setIsThinking(false); setEngineStatus('idle'); return;
      }
      const onToken = new Channel<string>();
      let firstToken = true;
      onToken.onmessage = (word: string) => {
        if (firstToken) { firstToken = false; setIsThinking(false); setEngineStatus('streaming'); }
        setNeuroReport(prev => (prev ?? '') + word);
      };
      await invoke('ask_neuro_engine', { content: pageContent, onToken });
      setNeuroReport(prev => (prev ?? '').replace(/^```markdown\n?/i, '').replace(/^```\n?/i, '').replace(/\n?```$/i, '').trim());
      setEngineStatus('idle');
    } catch (err) {
      console.error('Neuro Engine Error:', err);
      setNeuroReport('**Neuro Engine Error**\n\nCould not connect to Ollama.\nMake sure it is running: `ollama serve`');
      setIsThinking(false); setEngineStatus('idle');
    }
  };

  const runOrchestrator = async (req: string) => {
    const trimmed = req.trim();
    if (!trimmed) return;
    setOrchestratorRequest(trimmed);
    setOrchestratorEvents([]);
    setOrchestratorAnswer(null);
    setSplitMode('agent');
    setSplitActive(true);

    const workspaceTabs: Record<string, string[]> = {};
    for (const t of tabs) {
      if (!workspaceTabs[t.spaceId]) workspaceTabs[t.spaceId] = [];
      workspaceTabs[t.spaceId].push(t.id);
    }

    const onEvent = new Channel<OrchestratorEventPayload>();
    onEvent.onmessage = (ev) => {
      setOrchestratorEvents((prev) => [...prev, ev]);
      if (ev.type === 'merged') {
        setOrchestratorAnswer(ev.answer);
      } else if (ev.type === 'route_to_ui') {
        if (ev.target === 'neuro') runNeuroEngine();
        else if (ev.target === 'study') setSplitMode('study');
      }
    };

    const onAgentEvent = new Channel<any>();
    try {
      await invoke('orchestrate_request', {
        activeWorkspace: activeSpace,
        workspaceTabs,
        request: trimmed,
        onEvent,
        onAgentEvent,
      });
    } catch (err: any) {
      setOrchestratorEvents((prev) => [
        ...prev,
        { type: 'error', msg: err?.message || String(err) },
      ]);
    }
  };

  const transformPage = async () => { if (!activeTabId) return; try { await invoke('transform_page', { tabId: activeTabId }); } catch (e) { console.error(e); } };

  return (
    <div className={`sylva-root ${!sidebarOpen ? 'sidebar-closed' : ''}`} style={{ '--accent': accent } as React.CSSProperties}>      
      <MiniDock 
        activeTabId={activeTabId}
        tabs={spaceTabs}
        switchTab={switchTab}
        setSidebarOpen={setSidebarOpen}
        sidebarOpen={sidebarOpen}
      />
      <Sidebar 
        sidebarOpen={sidebarOpen}
        activeSpace={activeSpace}
        accent={accent}
        activeTabId={activeTabId}
        pinnedTabs={pinnedTabs}
        spaceFolders={spaceFolders}
        spaceTabs={spaceTabs}
        regularTabs={regularTabs}
        engineStatus={engineStatus}
        setCmdOpen={setCmdOpen}
        setSpacesView={setSpacesView}
        addFolder={addFolder}
        switchSpace={switchSpace}
        setActiveTabId={setActiveTabId}
        setUrlInput={setUrlInput}
        switchTab={switchTab}
        closeTab={closeTab}
        pinTab={pinTab}
        toggleFolder={toggleFolder}
        runNeuroEngine={runNeuroEngine}
        transformPage={transformPage}
        setSplitActive={setSplitActive}
        tabs={tabs}
        setTabs={setTabs}
        profile={profile}
        setProfile={setProfile}
        renameFolder={renameFolder}
        deleteFolder={deleteFolder}
        setMemoryView={setMemoryView}
        setPreferencesView={setPreferencesView}
        workspaceAgentStatus={workspaceAgentStatus}
      />

      <main className="main-area">
        <div className="site-dimmer" onClick={() => setSidebarOpen(false)} />
        <Topbar 
          activeTabId={activeTabId}
          setSidebarOpen={setSidebarOpen}
          urlFocused={urlFocused}
          setUrlFocused={setUrlFocused}
          urlRef={urlRef}
          urlInput={urlInput}
          setUrlInput={setUrlInput}
          handleNavigate={handleNavigate}
          setCmdOpen={setCmdOpen}
          engineStatus={engineStatus}
          runNeuroEngine={runNeuroEngine}
        />
        <div className="viewport">
          <WebviewArea 
            activeTabId={activeTabId}
            workspaceId={activeSpace}
            splitActive={splitActive}
            splitMode={splitMode}
            agentTask={agentTask}
            setSplitActive={setSplitActive}
            containerRef={containerRef}
            space={space}
            accent={accent}
            urlInput={urlInput}
            setUrlInput={setUrlInput}
            handleNavigate={handleNavigate}
            navigate={navigate}
            spaceTabs={spaceTabs}
            profile={profile}
            onWorkspaceAgentStatus={(wsId, st) =>
              setWorkspaceAgentStatus(prev => ({ ...prev, [wsId]: st }))
            }
            orchestratorRequest={orchestratorRequest}
            orchestratorEvents={orchestratorEvents}
            orchestratorAnswer={orchestratorAnswer}
            onCloseOrchestrator={() => setOrchestratorRequest('')}
          />
          <NeuroPanel 
            isThinking={isThinking} 
            neuroReport={neuroReport} 
            engineStatus={engineStatus} 
            accent={accent} 
            statusLabel={statusLabel} 
            onClose={() => { setNeuroReport(null); setIsThinking(false); setEngineStatus('idle'); }} 
            onConfirm={confirmNeuroEngine}
          />
        </div>
      </main>

      <CommandBar cmdOpen={cmdOpen} setCmdOpen={setCmdOpen} cmdRef={cmdRef} cmdQuery={cmdQuery} setCmdQuery={setCmdQuery} handleCmdSubmit={handleCmdSubmit} tabs={tabs} switchTab={switchTab} navigate={navigate} onOrchestrate={runOrchestrator} />
      <SpacesModal spacesView={spacesView} setSpacesView={setSpacesView} activeSpace={activeSpace} tabs={tabs} switchSpace={switchSpace} />
      <MemoryModal isOpen={memoryView} onClose={() => setMemoryView(false)} activeSpace={activeSpace} accent={accent} onOpenUrl={navigate} />
      <PreferencesModal isOpen={preferencesView} onClose={() => setPreferencesView(false)} accent={accent} />
    </div>
  );
}