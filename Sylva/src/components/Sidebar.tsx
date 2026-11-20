import { 
  Search, Folder, FolderOpen, Plus, X, Ghost, BookOpen, 
  SplitSquareHorizontal, Star, Globe, GripVertical, Layers, Brain, Database, SlidersHorizontal
} from "lucide-react";
import { invoke } from "@tauri-apps/api/core";
import { Tab, FolderItem, CognitiveProfile } from "../types";
import { SPACE_ICONS, DEFAULT_SPACES, SPACE_ACCENT, faviconUrl, cleanUrl } from "../utils";

import { 
  DndContext, closestCenter, KeyboardSensor, PointerSensor, 
  useSensor, useSensors, DragEndEvent, useDroppable
} from '@dnd-kit/core';
import { 
  arrayMove, SortableContext, sortableKeyboardCoordinates, 
  verticalListSortingStrategy, useSortable
} from '@dnd-kit/sortable';
import { CSS } from '@dnd-kit/utilities';

type SidebarProps = {
  sidebarOpen: boolean; activeSpace: string; accent: string; activeTabId: string | null;
  pinnedTabs: Tab[]; spaceFolders: FolderItem[]; spaceTabs: Tab[]; regularTabs: Tab[]; engineStatus: string;
  setCmdOpen: (v: boolean) => void; setSpacesView: (v: boolean) => void; addFolder: () => void;
  switchSpace: (id: string) => void; setActiveTabId: (id: string | null) => void; setUrlInput: (v: string) => void;
  switchTab: (id: string) => void; closeTab: (e: React.MouseEvent, id: string) => void; pinTab: (id: string) => void;
  toggleFolder: (id: string) => void; runNeuroEngine: () => void; transformPage: () => void;
  setSplitActive: React.Dispatch<React.SetStateAction<boolean>>; tabs: Tab[]; setTabs: React.Dispatch<React.SetStateAction<Tab[]>>;
  renameFolder: (id: string, name: string) => void; deleteFolder: (id: string) => void;
  profile: CognitiveProfile; setProfile: (p: CognitiveProfile) => void;
  setMemoryView: (v: boolean) => void;
  setPreferencesView: (v: boolean) => void;
  workspaceAgentStatus: Record<string, string>;
};

function DroppableZone({ id, title, children, className = "", style = {} }: any) {
  const { setNodeRef } = useDroppable({ id });
  return (
    <div ref={setNodeRef} className={className} style={style}>
      {title && <div className="sidebar-label m-0" style={{fontSize: 9, margin: '8px 0 8px 8px', color: 'rgba(255,255,255,0.3)', letterSpacing: '0.1em', textTransform: 'uppercase'}}>{title}</div>}
      {children}
    </div>
  );
}
function SortableTabItem({ tab, isActive, accent, indent = false, switchTab, closeTab, pinTab }: any) {
  const { attributes, listeners, setNodeRef, transform, transition, isDragging } = useSortable({ id: tab.id });
  const style = { transform: CSS.Transform.toString(transform), transition, zIndex: isDragging ? 50 : 1, opacity: isDragging ? 0.4 : 1 };
  const fav = faviconUrl(tab.url);

  return (
    <div ref={setNodeRef} style={style} className={`nav-item ${isActive ? 'active' : ''} ${indent ? 'indent' : ''} group`} onClick={() => switchTab(tab.id)} onContextMenu={e => { e.preventDefault(); pinTab(tab.id); }}>
      <div {...attributes} {...listeners} className="opacity-0 group-hover:opacity-100 cursor-grab text-white/20 hover:text-white/60 transition-opacity" style={{ padding: '2px', marginLeft: '-6px' }}>
        <GripVertical size={12} />
      </div>
      {fav ? <img src={fav} style={{width: 14, height: 14, borderRadius: 4, flexShrink: 0}} alt="" onError={e => { (e.currentTarget as HTMLImageElement).style.display = 'none'; }} /> : <Globe size={13} style={{flexShrink: 0}}/>}
      <span className="item-text">{tab.title || cleanUrl(tab.url)}</span>
      {tab.status === 'pinned' && !tab.folderId && <Star size={10} strokeWidth={2} style={{ color: accent, flexShrink: 0 }} />}
      <button className="item-close opacity-0 group-hover:opacity-100 transition-opacity" style={{background: 'transparent', border: 'none', color: 'rgba(255,255,255,0.3)', cursor: 'pointer', flexShrink: 0}} onClick={e => { e.stopPropagation(); closeTab(e, tab.id); }}><X size={12} strokeWidth={2.5} /></button>
    </div>
  );
}
function SortableFavoriteItem({ tab, isActive, switchTab }: any) {
  const { attributes, listeners, setNodeRef, transform, transition, isDragging } = useSortable({ id: tab.id });
  const style = { transform: CSS.Transform.toString(transform), transition, zIndex: isDragging ? 50 : 1, opacity: isDragging ? 0.4 : 1 };
  const fav = faviconUrl(tab.url);

  return (
    <div ref={setNodeRef} style={style} {...attributes} {...listeners} className={`fav-item ${isActive ? 'active' : ''}`} onClick={() => switchTab(tab.id)}>
      {fav ? <img src={fav} style={{width: 20, height: 20, borderRadius: 6}} alt="" /> : <Globe size={18} color="rgba(255,255,255,0.6)" />}
      <span className="fav-item-title">{tab.title ? tab.title.split(' ')[0] : cleanUrl(tab.url)}</span>
    </div>
  );
}
export function MiniDock({ activeTabId, tabs, switchTab, setSidebarOpen }: any) {
  return (
    <div style={{ position: 'absolute', top: 0, left: 0, width: 60, height: '100vh', background: 'rgba(10, 9, 15, 0.4)', display: 'flex', flexDirection: 'column', alignItems: 'center', paddingTop: 24, zIndex: 40, backdropFilter: 'blur(16px)', WebkitBackdropFilter: 'blur(16px)' }}>
      <div style={{ position: 'absolute', right: 0, top: 0, bottom: 0, width: '2px', background: 'linear-gradient(to bottom, transparent 0%, #A259FF 30%, #FF7B54 70%, transparent 100%)', boxShadow: '-2px 0 10px rgba(162, 89, 255, 0.4)' }} />
      <div style={{position: 'absolute', inset: 0, cursor: 'pointer', zIndex: 0}} onClick={() => setSidebarOpen(true)} title="Open Sidebar" />
      <div style={{ width: 18, height: 18, borderRadius: '50%', border: '1.5px solid #A259FF', boxShadow: '0 0 8px #A259FF, inset 0 0 8px #A259FF', marginBottom: 32, zIndex: 10 }} />
      <div style={{display: 'flex', flexDirection: 'column', gap: 12, zIndex: 10}}>
        {tabs.slice(0, 5).map((tab: Tab) => {
          const fav = faviconUrl(tab.url);
          const isActive = activeTabId === tab.id;
          return (
            <div key={tab.id} onClick={(e) => { e.stopPropagation(); switchTab(tab.id); }} title={tab.title} className="bottom-tool-btn" style={{ width: 36, height: 36, borderRadius: 10, background: isActive ? 'rgba(255,255,255,0.1)' : 'transparent', boxShadow: isActive ? 'inset 2px 0 0 #A259FF' : 'none' }}>
              {fav ? <img src={fav} style={{width: 18, height: 18, borderRadius: 4}} alt="" /> : <Globe size={15} color="rgba(255,255,255,0.4)" />}
            </div>
          );
        })}
      </div>
    </div>
  );
}

export function Sidebar({
  sidebarOpen, activeSpace, accent, activeTabId, spaceTabs, spaceFolders,
  engineStatus, setCmdOpen, setSpacesView, addFolder, switchSpace, 
  setActiveTabId, setUrlInput, switchTab, closeTab, pinTab, 
  toggleFolder, runNeuroEngine, transformPage, setSplitActive, setTabs, renameFolder, deleteFolder, profile, setProfile, setMemoryView, setPreferencesView, workspaceAgentStatus
}: SidebarProps) {

  const sidebarPath = "M 0,0 L 280,0 C 277,122 137,298 231,254 C 143,443 314,493 247,690 C 143,618 98,767 280,800 L 0,800 Z";

  const favoriteTabs = spaceTabs.filter(t => t.status === 'favorite');
  const pinnedTabs = spaceTabs.filter(t => t.status === 'pinned' && !t.folderId);
  const regularTabs = spaceTabs.filter(t => t.status === 'today');

  const sensors = useSensors(
    useSensor(PointerSensor, { activationConstraint: { distance: 5 } }),
    useSensor(KeyboardSensor, { coordinateGetter: sortableKeyboardCoordinates })
  );

  const handleDragEnd = (event: DragEndEvent) => {
    const { active, over } = event;
    if (!over) return;

    setTabs((items: Tab[]) => {
      const oldIndex = items.findIndex(t => t.id === active.id);
      if (oldIndex === -1) return items;
      
      const draggedTab = items[oldIndex];
      let newItems = [...items];
      const overId = over.id.toString();
      if (overId.startsWith('zone-')) {
        if (overId.startsWith('zone-folder-')) {
          const targetFolderId = overId.replace('zone-folder-', '');
          if (draggedTab.status !== 'pinned' || draggedTab.folderId !== targetFolderId) {
            newItems[oldIndex] = { ...draggedTab, status: 'pinned', folderId: targetFolderId };
          }
        } else {
          const newStatus = overId.replace('zone-', '') as Tab['status'];
          if (draggedTab.status !== newStatus || draggedTab.folderId !== undefined) {
            newItems[oldIndex] = { ...draggedTab, status: newStatus, folderId: undefined };
          }
        }
        const item = newItems.splice(oldIndex, 1)[0];
        newItems.push(item);
        return newItems;
      }
      const newIndex = items.findIndex(t => t.id === overId);
      if (newIndex !== -1) {
        const targetTab = items[newIndex];
        if (draggedTab.status !== targetTab.status || draggedTab.folderId !== targetTab.folderId) {
          newItems[oldIndex] = { ...draggedTab, status: targetTab.status, folderId: targetTab.folderId };
        }
        return arrayMove(newItems, oldIndex, newIndex);
      }
      return items;
    });
  };
  return (
    <aside className={`eclipse-sidebar ${!sidebarOpen ? 'closed' : ''}`} data-tauri-drag-region>
      <svg className="sidebar-svg" viewBox="0 0 280 800" preserveAspectRatio="none">
        <defs>
          <linearGradient id="neonEdge" x1="0%" y1="0%" x2="0%" y2="100%">
            <stop offset="0%" stopColor="transparent" />
            <stop offset="30%" stopColor="#A259FF" />
            <stop offset="70%" stopColor="#FF7B54" />
            <stop offset="100%" stopColor="transparent" />
          </linearGradient>
          <filter id="glow" x="-20%" y="-20%" width="140%" height="140%">
            <feGaussianBlur stdDeviation="4" result="blur" />
            <feComposite in="SourceGraphic" in2="blur" operator="over" />
          </filter>
        </defs>
        <path d={sidebarPath} fill="rgba(10, 9, 15, 0.75)" stroke="url(#neonEdge)" strokeWidth="2.5" filter="url(#glow)" />
      </svg>
      <div className="sidebar-traffic-lights no-drag">
        <div className="tl-dot tl-red" onClick={() => invoke('close_window')} />
        <div className="tl-dot tl-amber" onClick={() => invoke('minimize_window')} />
        <div className="tl-dot tl-green" onClick={() => invoke('maximize_window')} />
      </div>
      <div className="sidebar-content no-drag">
        <div className="sidebar-brand">
          <span className="brand-text">SYLVA</span>
          <div className="brand-orb" />
        </div>
        <div className="nav-list" style={{marginBottom: 16}}>
          {DEFAULT_SPACES.map(s => {
            const wsStatus = workspaceAgentStatus[s.id];
            const dotColor =
              wsStatus === 'running' ? '#34d399' :
              wsStatus === 'waiting_confirm' ? '#fbbf24' :
              wsStatus === 'error' ? '#f87171' :
              null;
            return (
              <div key={s.id} className={`nav-item ${activeSpace === s.id && activeTabId === null ? 'active' : ''}`} onClick={() => switchSpace(s.id)}>
                <span style={{ color: SPACE_ACCENT[s.id], flexShrink: 0 }}>{SPACE_ICONS[s.id]}</span>
                <span className="item-text">{s.name}</span>
                {dotColor && (
                  <span
                    title={`Agent: ${wsStatus}`}
                    style={{
                      width: 7,
                      height: 7,
                      borderRadius: '50%',
                      background: dotColor,
                      marginLeft: 'auto',
                      flexShrink: 0,
                      boxShadow: `0 0 6px ${dotColor}`,
                    }}
                  />
                )}
              </div>
            );
          })}
        </div>
        <div style={{display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 8}}>
          <div className="sidebar-label m-0" style={{fontSize: 9, margin: 0, color: 'rgba(255,255,255,0.4)', letterSpacing: '0.15em', textTransform: 'uppercase'}}>Collections</div>
          <div style={{display: 'flex', gap: 6}}>
            <Search size={14} className="collection-icon" onClick={() => setCmdOpen(true)} />
            <Folder size={14} className="collection-icon" onClick={addFolder} />
            <Plus size={14} className="collection-icon" onClick={() => { if (activeTabId) invoke('hide_tab', { tabId: activeTabId }); setActiveTabId(null); setUrlInput(''); }} />
          </div>
        </div>

        <DndContext sensors={sensors} collisionDetection={closestCenter} onDragEnd={handleDragEnd}>
          <div className="nav-list flex-1 no-scrollbar" style={{overflowY: 'auto', paddingBottom: 60}}>
            <SortableContext items={spaceTabs.map(t => t.id)} strategy={verticalListSortingStrategy}>
              <DroppableZone id="zone-favorite">
                <div className="favorites-grid">
                  {favoriteTabs.map(tab => (
                    <SortableFavoriteItem key={tab.id} tab={tab} isActive={activeTabId === tab.id} switchTab={switchTab} />
                  ))}
                </div>
              </DroppableZone>

              <DroppableZone id="zone-pinned" title="Pinned">
                                {pinnedTabs.map(tab => (
                  <SortableTabItem key={tab.id} tab={tab} isActive={activeTabId === tab.id} accent={accent} switchTab={switchTab} closeTab={closeTab} pinTab={pinTab} />
                ))}
                                {spaceFolders.map(folder => {
                  const fTabs = spaceTabs.filter(t => t.status === 'pinned' && t.folderId === folder.id);
                  return (
                    <div key={folder.id} className="mt-1 mb-1">
                      <div 
                        className="nav-item group" 
                        onClick={() => toggleFolder(folder.id)}
                        onContextMenu={e => { e.preventDefault(); deleteFolder(folder.id); }}
                        onDoubleClick={() => { const name = prompt("Rename folder:", folder.name); if(name) renameFolder(folder.id, name); }}
                        title="Double-click to rename, Right-click to delete"
                      >
                        {folder.isOpen ? <FolderOpen size={13} style={{ color: accent, flexShrink: 0 }} /> : <Folder size={13} style={{ color: accent, flexShrink: 0 }} />}
                        <span className="item-text">{folder.name}</span>
                        <span className="text-[10px] opacity-0 group-hover:opacity-100 transition-opacity" style={{ color: accent }}>{fTabs.length}</span>
                      </div>

                      {folder.isOpen && (
                        <DroppableZone id={`zone-folder-${folder.id}`} className="flex flex-col gap-[4px]l mt-1 mb-2 ml-[14px] pl-3 border-l" style={{ borderColor: 'rgba(255,255,255,0.05)', minHeight: '24px' }}>
                          <SortableContext items={fTabs.map(t => t.id)} strategy={verticalListSortingStrategy}>
                            {fTabs.map(tab => (
                              <SortableTabItem key={tab.id} tab={tab} isActive={activeTabId === tab.id} accent={accent} switchTab={switchTab} closeTab={closeTab} pinTab={pinTab} />
                            ))}
                            {fTabs.length === 0 && <div style={{padding: '6px 10px', fontSize: 10, color: 'rgba(255,255,255,0.2)', fontStyle: 'italic'}}>Empty folder</div>}
                          </SortableContext>
                        </DroppableZone>
                      )}
                    </div>
                  );
                })}

                {pinnedTabs.length === 0 && spaceFolders.length === 0 && <div style={{padding: '8px', fontSize: 10, color: 'rgba(255,255,255,0.2)', textAlign: 'center', border: '1px dashed rgba(255,255,255,0.1)', borderRadius: 8}}>Drag tabs here to pin</div>}
              </DroppableZone>

              <DroppableZone id="zone-today" title="Today" className="mt-4 pt-2 border-t border-white/5">
                {regularTabs.map(tab => (
                  <SortableTabItem key={tab.id} tab={tab} isActive={activeTabId === tab.id} accent={accent} switchTab={switchTab} closeTab={closeTab} pinTab={pinTab} />
                ))}
              </DroppableZone>

            </SortableContext>
          </div>
        </DndContext>

        <div className="sidebar-bottom-tools">
          <button className={`bottom-tool-btn ${engineStatus !== 'idle' ? 'active' : ''}`} onClick={runNeuroEngine} disabled={!activeTabId || engineStatus !== 'idle'} title="Neuro Engine"><Ghost size={14} /></button>
          <button className="bottom-tool-btn" onClick={transformPage} disabled={!activeTabId} title="Reader Mode"><BookOpen size={14} /></button>
          <button className="bottom-tool-btn" onClick={() => setSpacesView(true)} title="All Spaces"><Layers size={14} /></button>
          <button className="bottom-tool-btn" onClick={() => setMemoryView(true)} title="Memory"><Database size={14} /></button>
          <button className="bottom-tool-btn" onClick={() => setPreferencesView(true)} title="Preferences"><SlidersHorizontal size={14} /></button>
          <button className="bottom-tool-btn" onClick={() => setSplitActive(p => !p)} disabled={!activeTabId} title="Split View"><SplitSquareHorizontal size={14} /></button>
          <button className="bottom-tool-btn" onClick={() => {
            if (profile === 'general') setProfile('adhd');
            else if (profile === 'adhd') setProfile('dementia');
            else setProfile('general');
          }} title={`Profile: ${profile}`}><Brain size={14} color={profile !== 'general' ? accent : 'currentColor'} /></button>
        </div>
      </div>
    </aside>
  );
}