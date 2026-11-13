
export type Space = {
  id: string;
  name: string;
  themeColor: string;
  gradient: [string, string];
  favorites: string[];
};

export type FolderItem = {
  id: string;
  name: string;
  spaceId: string;
  isOpen: boolean;
};

export type TabStatus = 'favorite' | 'pinned' | 'today';

export type Tab = {
  id: string;
  url: string;
  title: string;
  spaceId: string;
  status: TabStatus; // Replaces the old 'isPinned' boolean
  folderId?: string; // Only applies if status is 'pinned'
  lastAccessed: number; // Crucial for auto-archiving "Today" tabs later
  order: number;
};

export type CognitiveProfile = 'general' | 'adhd' | 'dementia';

