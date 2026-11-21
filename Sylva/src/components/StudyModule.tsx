import { useState, useRef } from "react";
import { Brain, FileText, Headphones, Share2, Download, Zap, Play, Square } from "lucide-react";
import { CognitiveProfile } from "../types";
import { invoke, Channel } from "@tauri-apps/api/core";
import ReactMarkdown from "react-markdown";

const audioContext = new (window.AudioContext || (window as any).webkitAudioContext)();
let currentAudioSource: AudioBufferSourceNode | null = null;

const playAudioBuffer = async (wavBytes: Uint8Array): Promise<void> => {
  // We have to copy the buffer slice because decodeAudioData detaches the array buffer
  const audioBuffer = await audioContext.decodeAudioData(wavBytes.buffer.slice(0));
  const source = audioContext.createBufferSource();
  source.buffer = audioBuffer;
  source.connect(audioContext.destination);
  source.start();
  currentAudioSource = source;
  return new Promise(resolve => {
    source.onended = () => {
      currentAudioSource = null;
      resolve();
    };
  });
};

const stopAudio = () => {
  if (currentAudioSource) {
    currentAudioSource.stop();
    currentAudioSource = null;
  }
};

type StudyModuleProps = {
  profile: CognitiveProfile;
  accent: string;
  activeTabId: string | null;
};

export function StudyModule({ accent, activeTabId }: StudyModuleProps) {
  const [isGenerating, setIsGenerating] = useState(false);
  const [generatedContent, setGeneratedContent] = useState<string | null>(null);
  const [isPlaying, setIsPlaying] = useState(false);
  const [isPodcast, setIsPodcast] = useState(false);
  const isPlayingRef = useRef(false);

  const playPodcast = async () => {
    if (!generatedContent || isPlaying) return;
    setIsPlaying(true);
    isPlayingRef.current = true;
    
    const lines = generatedContent.split('\n');
    const segments: { speaker: string, text: string }[] = [];
    let currentSpeaker = '';
    let currentText = '';
    
    for (const line of lines) {
      const benMatch = line.match(/^\*\*Ben:\*\*\s*(.*)/i);
      const gwenMatch = line.match(/^\*\*Gwen:\*\*\s*(.*)/i);
      
      if (benMatch) {
        if (currentSpeaker && currentText) segments.push({ speaker: currentSpeaker, text: currentText.trim() });
        currentSpeaker = 'ben';
        currentText = benMatch[1] + ' ';
      } else if (gwenMatch) {
        if (currentSpeaker && currentText) segments.push({ speaker: currentSpeaker, text: currentText.trim() });
        currentSpeaker = 'gwen';
        currentText = gwenMatch[1] + ' ';
      } else if (currentSpeaker) {
        currentText += line + ' ';
      }
    }
    if (currentSpeaker && currentText) segments.push({ speaker: currentSpeaker, text: currentText.trim() });
    
    for (const segment of segments) {
      if (!isPlayingRef.current) break;
      if (!segment.text) continue;
      
      try {
        const wavBytes = await invoke<number[]>('generate_speech', { text: segment.text, voice: segment.speaker });
        if (!isPlayingRef.current) break;
        if (!wavBytes || wavBytes.length === 0) continue;
        await playAudioBuffer(new Uint8Array(wavBytes));
      } catch (e) {
        console.error("TTS failed", e);
      }
    }
    
    setIsPlaying(false);
    isPlayingRef.current = false;
  };

  const handleStopPodcast = () => {
    stopAudio();
    setIsPlaying(false);
    isPlayingRef.current = false;
  };

  const generateMaterial = async (type: 'concept_map' | 'podcast_notes') => {
    if (!activeTabId) return;
    setIsGenerating(true);
    setGeneratedContent("");
    setIsPodcast(type === 'podcast_notes');

    try {
      let pageContent: string;
      try {
          pageContent = await invoke<string>('extract_page_content', { tabId: activeTabId });
      } catch {
          pageContent = "Unable to extract text from this page. Please try another page.";
      }
      
      if (!pageContent || pageContent.length < 50) {
        setGeneratedContent("Not enough content to generate materials.");
        setIsGenerating(false);
        return;
      }

      let prompt = "";
      if (type === 'concept_map') {
        prompt = `You are an expert tutor. First, ignore all website navigation menus, links, ads, and boilerplate (like "Courses", "Tutorials", "Jobs", "Login", etc.) at the beginning of the text. 
Focus ONLY on the core educational content. 
Create a "Structured Study Pathway" from this content. 
Format it beautifully using markdown. Use headings (##) for major learning phases or core concepts, and nested bullet points to show relationships, definitions, and step-by-step progression. Make it a proper study flow. Do not output any conversational filler:\n\n${pageContent}`;
      } else {
        prompt = `You are a scriptwriter for an engaging educational podcast. First, ignore all website navigation menus, links, ads, and boilerplate at the beginning of the text. 
Focus ONLY on the core article content.
Write a lively, fun, and highly educational podcast transcript between two hosts: **Ben** and **Gwen**.
They should be discussing the main concepts of the text in a conversational, back-and-forth way.
- **Ben** is the curious learner who asks great questions and brings up relatable examples.
- **Gwen** is the knowledgeable expert who explains things clearly, using analogies to break down complex topics.
The script should be detailed enough to be a 5-minute podcast segment. 
Format the script beautifully in markdown using bold names:
**Ben:** [dialogue]
**Gwen:** [dialogue]
Do not output any introductory or concluding conversational filler outside the script itself:\n\n${pageContent}`;
      }

      const onToken = new Channel<string>();
      onToken.onmessage = (token: string) => {
        setGeneratedContent(prev => (prev || "") + token);
      };

      await invoke('ask_llm', { prompt, onToken });
    } catch (e) {
      console.error(e);
      setGeneratedContent("Error generating content. Make sure Ollama is running.");
    } finally {
      setIsGenerating(false);
    }
  };

  return (
    <div className="study-module" style={{ padding: '24px', color: '#fff', height: '100%', overflowY: 'auto', display: 'flex', flexDirection: 'column' }}>
      <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', marginBottom: '24px' }}>
        <div style={{ display: 'flex', alignItems: 'center', gap: '12px' }}>
          <div style={{ padding: '8px', background: 'rgba(255,255,255,0.05)', borderRadius: '12px', border: '1px solid rgba(255,255,255,0.1)' }}>
            <Brain size={20} color={accent} />
          </div>
          <h2 style={{ fontSize: '18px', fontWeight: 500, margin: 0 }}>Study Module</h2>
        </div>
        <div style={{ display: 'flex', gap: '8px' }}>
          <button style={{ background: 'transparent', border: '1px solid rgba(255,255,255,0.1)', borderRadius: '8px', padding: '6px 10px', color: 'rgba(255,255,255,0.7)', display: 'flex', alignItems: 'center', gap: '6px', cursor: 'pointer' }}>
            <Share2 size={12} /> <span style={{ fontSize: '11px' }}>Share</span>
          </button>
          <button style={{ background: accent, border: 'none', borderRadius: '8px', padding: '6px 10px', color: '#000', display: 'flex', alignItems: 'center', gap: '6px', cursor: 'pointer', fontWeight: 500 }}>
            <Download size={12} /> <span style={{ fontSize: '11px' }}>Export</span>
          </button>
        </div>
      </div>

      <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: '16px', marginBottom: '24px' }}>
        <button onClick={() => generateMaterial('concept_map')} disabled={isGenerating || !activeTabId} className="study-action-btn" style={{ background: 'rgba(255,255,255,0.03)', border: '1px solid rgba(255,255,255,0.08)', borderRadius: '12px', padding: '16px', display: 'flex', flexDirection: 'column', alignItems: 'center', gap: '12px', cursor: (isGenerating || !activeTabId) ? 'default' : 'pointer', transition: 'all 0.2s', opacity: (isGenerating || !activeTabId) ? 0.5 : 1 }}>
          <FileText size={24} color="rgba(255,255,255,0.8)" />
          <span style={{ fontSize: '13px', fontWeight: 500 }}>Generate Concept Map</span>
        </button>
        <button onClick={() => generateMaterial('podcast_notes')} disabled={isGenerating || !activeTabId} className="study-action-btn" style={{ background: 'rgba(255,255,255,0.03)', border: '1px solid rgba(255,255,255,0.08)', borderRadius: '12px', padding: '16px', display: 'flex', flexDirection: 'column', alignItems: 'center', gap: '12px', cursor: (isGenerating || !activeTabId) ? 'default' : 'pointer', transition: 'all 0.2s', opacity: (isGenerating || !activeTabId) ? 0.5 : 1 }}>
          <Headphones size={24} color="rgba(255,255,255,0.8)" />
          <span style={{ fontSize: '13px', fontWeight: 500 }}>Generate Podcast Script</span>
        </button>
      </div>

      <div style={{ background: 'rgba(0,0,0,0.2)', border: '1px solid rgba(255,255,255,0.05)', borderRadius: '16px', padding: '20px', flex: 1, display: 'flex', flexDirection: 'column' }}>
        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', marginBottom: '16px' }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: '8px' }}>
            <Zap size={14} color={accent} />
            <h3 style={{ margin: 0, fontSize: '14px', fontWeight: 500 }}>Generated Materials</h3>
          </div>
          {isPodcast && generatedContent && !isGenerating && (
            <button 
              onClick={isPlaying ? handleStopPodcast : playPodcast}
              style={{ 
                background: isPlaying ? 'rgba(255,50,50,0.1)' : accent, 
                border: isPlaying ? '1px solid rgba(255,50,50,0.3)' : 'none',
                borderRadius: '8px', padding: '6px 12px', 
                color: isPlaying ? '#ff6b6b' : '#000', 
                display: 'flex', alignItems: 'center', gap: '6px', 
                cursor: 'pointer', fontWeight: 500, fontSize: '12px' 
              }}>
              {isPlaying ? <Square size={12} fill="currentColor" /> : <Play size={12} fill="currentColor" />}
              {isPlaying ? 'Stop Podcast' : 'Play Podcast'}
            </button>
          )}
        </div>
        
        {isGenerating && !generatedContent ? (
          <div style={{ display: 'flex', flexDirection: 'column', alignItems: 'center', justifyContent: 'center', flex: 1, opacity: 0.5 }}>
            <div className="spinner" style={{ borderTopColor: accent, width: 24, height: 24, marginBottom: 16 }} />
            <p style={{ fontSize: '13px' }}>Processing document...</p>
          </div>
        ) : generatedContent ? (
          <div className="neuro-body" style={{ flex: 1, overflowY: 'auto' }}>
            <ReactMarkdown
              components={{
                h1: ({ children }) => <h1 className="md-h1" style={{ fontSize: '18px', marginBottom: '12px' }}>{children}</h1>,
                h2: ({ children }) => <h2 className="md-h2" style={{ fontSize: '16px', marginBottom: '10px' }}>{children}</h2>,
                h3: ({ children }) => <h3 className="md-h3" style={{ fontSize: '14px', marginBottom: '8px' }}>{children}</h3>,
                p: ({ children }) => <p className="md-p" style={{ fontSize: '13px', marginBottom: '12px', lineHeight: 1.5 }}>{children}</p>,
                ul: ({ children }) => <ul className="md-ul" style={{ paddingLeft: '16px', marginBottom: '12px' }}>{children}</ul>,
                li: ({ children }) => <li className="md-li" style={{ fontSize: '13px', marginBottom: '4px' }}>{children}</li>,
                strong: ({ children }) => <strong className="md-strong" style={{ fontWeight: 600 }}>{children}</strong>,
              }}
            >
              {generatedContent}
            </ReactMarkdown>
          </div>
        ) : (
          <div style={{ display: 'flex', flexDirection: 'column', alignItems: 'center', justifyContent: 'center', flex: 1, opacity: 0.5 }}>
            <FileText size={32} style={{ marginBottom: '16px' }} />
            <p style={{ fontSize: '13px', textAlign: 'center', maxWidth: '200px' }}>Select an action above to generate study materials for the active page.</p>
          </div>
        )}
      </div>
    </div>
  );
}
