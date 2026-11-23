import React, { useState, useRef, useEffect } from "react";
import { invoke, Channel } from "@tauri-apps/api/core";
import { Send, Sparkles, Maximize2, ArrowRight, Paperclip } from "lucide-react";

type Message = {
  id: string;
  role: 'user' | 'assistant';
  content: string;
};

export function SylvaCompanion() {
  const [query, setQuery] = useState('');
  const [messages, setMessages] = useState<Message[]>([]);
  const [currentStream, setCurrentStream] = useState('');
  const [isThinking, setIsThinking] = useState(false);
  const [isExpanded, setIsExpanded] = useState(false);
  const [isClosing, setIsClosing] = useState(false);
  const [rippleOrigin, setRippleOrigin] = useState({ x: 0, y: 0 });
  const fileInputRef = useRef<HTMLInputElement>(null);
  const messagesEndRef = useRef<HTMLDivElement>(null);
  const compactMessagesEndRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    messagesEndRef.current?.scrollIntoView({ behavior: "smooth" });
    compactMessagesEndRef.current?.scrollIntoView({ behavior: "smooth" });
  }, [messages, currentStream, isExpanded]);

  const handleAskSylva = async () => {
    if (!query.trim() || isThinking) return;
    
    const userPrompt = query.trim();
    setQuery('');
    setIsThinking(true);
    setCurrentStream('');
    
    if (userPrompt.startsWith('/agent ')) {
      const task = userPrompt.replace('/agent ', '');
      setMessages(prev => [...prev, { id: Date.now().toString(), role: 'user', content: userPrompt }]);
      setMessages(prev => [...prev, { id: (Date.now()+1).toString(), role: 'assistant', content: `Starting Agent Workflow: "${task}"... \nOpening in a new tab...` }]);
      
      const { emit } = await import('@tauri-apps/api/event');
      
      let targetUrl = `https://www.google.com/search?q=${encodeURIComponent(task)}`;
      const lowerTask = task.toLowerCase();
      
      if (lowerTask.includes('amazon')) targetUrl = 'https://www.amazon.com';
      else if (lowerTask.includes('gmail')) targetUrl = 'https://mail.google.com';
      else if (lowerTask.includes('youtube')) targetUrl = 'https://www.youtube.com';
      else if (lowerTask.includes('twitter') || lowerTask.includes('x.com')) targetUrl = 'https://twitter.com';
      else if (lowerTask.includes('github')) targetUrl = 'https://github.com';
      
      await emit('agent-task', { url: targetUrl, task });
      
      setIsThinking(false);
      return;
    }

    setMessages(prev => [...prev, { id: Date.now().toString(), role: 'user', content: userPrompt }]);

    let fullAssistantResponse = "";

    try {
      const onToken = new Channel<string>();
      onToken.onmessage = (word: string) => {
        fullAssistantResponse += word;
        setCurrentStream(fullAssistantResponse);
      };
      
      await invoke('chat_with_sylva', { prompt: userPrompt, onToken });
      
      setMessages(prev => [...prev, { id: Date.now().toString(), role: 'assistant', content: fullAssistantResponse }]);
      setCurrentStream('');
    } catch (err) {
      console.error(err);
      setMessages(prev => [...prev, { id: Date.now().toString(), role: 'assistant', content: "Sylva is offline. Check backend connection." }]);
      setCurrentStream('');
    } finally {
      setIsThinking(false);
    }
  };

  const handleFileUpload = (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    setQuery(`[Attached File: ${file.name}] Please analyze this document: `);
    if (fileInputRef.current) fileInputRef.current.value = '';
  };

  const handleExpand = (e: React.MouseEvent<HTMLButtonElement>) => {
    const rect = e.currentTarget.getBoundingClientRect();
    const x = rect.left + rect.width / 2;
    const y = rect.top + rect.height / 2;
    setRippleOrigin({ x, y });
    setIsExpanded(true);
    setIsClosing(false);
  };

  const handleClose = () => {
    setIsClosing(true);
    setTimeout(() => {
      setIsExpanded(false);
      setIsClosing(false);
    }, 850); 
  };

  const renderChatUI = (isExpandedView: boolean = false) => (
    <div className={`chat-ui-wrapper ${isExpandedView ? 'fs-chat-ui' : ''}`}>
            <div className={`sylva-orb-container ${isThinking ? 'thinking' : ''}`} style={isExpandedView ? { width: '160px', height: '160px', marginTop: '10px' } : {}}>
        <div className="sylva-orb-ring" />
        <div className="sylva-orb" style={isExpandedView ? { width: '120px', height: '120px' } : {}}/>
      </div>
      <h2 className="ai-greeting" style={isExpandedView ? { fontSize: '28px', marginBottom: '8px' } : {}}>
        {messages.length === 0 ? "How can I help you today?" : "Sylva is listening..."} 
        <Sparkles size={isExpandedView ? 28 : 16} style={{ color: '#A259FF', display: 'inline', marginLeft: '4px' }} />
      </h2>
      <p className="ai-subtitle" style={isExpandedView ? { marginBottom: '20px' } : {}}>Sylva AI Engine</p>
      <div 
        className={isExpandedView ? 'fs-message-list no-scrollbar' : 'ai-response no-scrollbar'} 
        style={{ display: (!isExpandedView && messages.length === 0) ? 'none' : 'flex' }}
      >
        {messages.map((msg) => (
          <div key={msg.id} className={`chat-message ${msg.role === 'user' ? 'user-message' : 'assistant-message'}`}>
            {msg.content}
          </div>
        ))}
        
        {isThinking && (
          <div className="chat-message assistant-message">
            {currentStream === '' ? <span style={{opacity: 0.5}}>Thinking...</span> : currentStream}
          </div>
        )}
        <div ref={isExpandedView ? messagesEndRef : compactMessagesEndRef} />
      </div>
      <div className={`ai-input-wrap ${isExpandedView ? 'fs-input-wrap' : ''}`}>
        <input type="file" ref={fileInputRef} onChange={handleFileUpload} className="ai-hidden-file-input" />
        
        <button className="ai-attach-btn" onClick={() => fileInputRef.current?.click()} title="Attach a file">
          <Paperclip size={18} />
        </button>

        <input 
          type="text"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={(e) => { if (e.key === 'Enter') handleAskSylva(); }}
          placeholder="Ask Sylva anything..."
          style={isExpandedView ? { padding: '20px 60px 20px 16px', fontSize: '15px', marginLeft: 0 } : { marginLeft: 0 }}
        />
        
        <button 
          className="send-btn"
          onClick={handleAskSylva} 
          disabled={!query.trim() || isThinking}
          style={isExpandedView ? { width: '44px', height: '44px', right: '10px' } : { right: '6px' }}
        >
          <Send size={isExpandedView ? 18 : 14} />
        </button>
      </div>
    </div>
  );

  return (
    <>
      <div className="dash-widget widget-ai">
        <button className="ai-expand-btn" onClick={handleExpand} title="Enter Full Screen Chat">
          <Maximize2 size={14} />
        </button>
        {renderChatUI(false)}
      </div>

      {isExpanded && (
        <div 
          className={`ai-full-screen-view ${isClosing ? 'closing' : ''}`}
          style={{ '--origin-x': `${rippleOrigin.x}px`, '--origin-y': `${rippleOrigin.y}px` } as React.CSSProperties}
        >
          <div className="fs-header">
            <button className="fs-back-btn" onClick={handleClose}>
               Back to Dashboard <ArrowRight size={18} />
            </button>
          </div>
          <div className="fs-content">
            {renderChatUI(true)}
          </div>
        </div>
      )}
    </>
  );
}