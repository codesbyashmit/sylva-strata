import React from "react"; // Added to fix JSX issues
import { User, Briefcase, FlaskConical } from "lucide-react";
import { Space } from "./types";

export const SPACE_ICONS: Record<string, React.ReactNode> = {
  personal: <User size={15} strokeWidth={1.5} />,
  work: <Briefcase size={15} strokeWidth={1.5} />,
  research: <FlaskConical size={15} strokeWidth={1.5} />,
};

export const DEFAULT_SPACES: Space[] = [
  { 
    id: 'personal', 
    name: 'Personal', 
    gradient: ['#1a1035', '#0d1f3c'], 
    themeColor: '#6ea8fe', 
    favorites: [] 
  },
  { 
    id: 'work', 
    name: 'Work', 
    gradient: ['#051a14', '#0a2818'], 
    themeColor: '#34d399', 
    favorites: [] 
  },
  { 
    id: 'research', 
    name: 'Research', 
    gradient: ['#1a0d2e', '#130a24'], 
    themeColor: '#c084fc', 
    favorites: [] 
  },
];

export const SPACE_ACCENT: Record<string, string> = {
  personal: '#6ea8fe',
  work: '#34d399',
  research: '#c084fc',
};

export const QUICK_SITES = [
  { name: 'GitHub', letter: 'G', url: 'https://github.com', bg: '#161b22' },
  { name: 'YouTube', letter: 'Y', url: 'https://youtube.com', bg: '#ff0000' },
  { name: 'Figma', letter: 'F', url: 'https://figma.com', bg: '#a259ff' },
  { name: 'Gmail', letter: 'G', url: 'https://mail.google.com', bg: '#ea4335' },
  { name: 'Twitter', letter: 'X', url: 'https://x.com', bg: '#111111' },
  { name: 'Reddit', letter: 'R', url: 'https://reddit.com', bg: '#ff4500' },
  { name: 'Notion', letter: 'N', url: 'https://notion.so', bg: '#191919' },
  { name: 'Add', letter: '+', url: '', bg: 'transparent', isAdd: true },
];

export function faviconUrl(url: string): string | null {
  try {
    const u = new URL(url.startsWith('http') ? url : `https://${url}`);
    return `https://www.google.com/s2/favicons?domain=${u.hostname}&sz=32`;
  } catch {
    return null;
  }
}

export function cleanUrl(url: string): string {
  if (!url) return "";
  return url.replace(/^https?:\/\/(www\.)?/, '').split('/')[0];
}
export function formatUrl(input: string): string {
  const trimmed = input.trim();
  if (!trimmed) return "";
  if (trimmed.includes(" ")) {
    return `http://127.0.0.1:8000/?q=${encodeURIComponent(trimmed)}`;
  }
  if (/^https?:\/\//i.test(trimmed)) {
    return trimmed;
  }
  const domainRegex = /^([a-zA-Z0-9-]+\.)+[a-zA-Z]{2,}(:\d+)?(\/.*)?$/;
  const localhostRegex = /^localhost:\d+(\/.*)?$/;

  if (domainRegex.test(trimmed) || localhostRegex.test(trimmed)) {
    return `https://${trimmed}`;
  }

  return `http://127.0.0.1:8000/?q=${encodeURIComponent(trimmed)}`;
}