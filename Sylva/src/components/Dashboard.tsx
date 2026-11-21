import { useEffect, useRef, useState } from "react";
import { Search, ArrowRight, Sun, CloudRain, Sparkles, Activity, Image as ImageIcon, RotateCcw, Quote } from "lucide-react";
import { Space, Tab, CognitiveProfile } from "../types";
import { QUICK_SITES, faviconUrl, cleanUrl } from "../utils";
import { SylvaCompanion } from "./SylvaCompanion";

type DashboardProps = {
  space: Space;
  accent: string;
  urlInput: string;
  setUrlInput: (v: string) => void;
  handleNavigate: (e: React.KeyboardEvent<HTMLInputElement>) => void;
  onSiteClick: (url: string) => void;
  tabs: Tab[];
  profile: CognitiveProfile;
};

function FocusTimer() {
  const [timeLeft, setTimeLeft] = useState(25 * 60);
  const [isActive, setIsActive] = useState(false);

  useEffect(() => {
    let interval: ReturnType<typeof setInterval> | null = null;
    
    if (isActive && timeLeft > 0) {
      interval = setInterval(() => {
        setTimeLeft(time => time - 1);
      }, 1000);
    } else if (timeLeft === 0) {
      setIsActive(false);
    }
    return () => { if (interval) clearInterval(interval); };
  }, [isActive, timeLeft]);

  const toggleTimer = () => setIsActive(!isActive);
  const resetTimer = () => { setIsActive(false); setTimeLeft(25 * 60); };

  const mins = Math.floor(timeLeft / 60).toString().padStart(2, '0');
  const secs = (timeLeft % 60).toString().padStart(2, '0');

  return (
    <div className="dash-widget" style={{ padding: '20px' }}>
      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: '16px' }}>
        <h3 className="widget-title" style={{ margin: 0 }}>Focus Session</h3>
        <button onClick={resetTimer} title="Reset Timer" style={{ background: 'transparent', border: 'none', color: 'rgba(255,255,255,0.3)', cursor: 'pointer', display: 'flex', alignItems: 'center', transition: 'color 0.2s' }}>
          <RotateCcw size={12} className="hover:text-white" />
        </button>
      </div>
      
      <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}>
        <div style={{ display: 'flex', flexDirection: 'column' }}>
          <span style={{ fontSize: '36px', color: '#fff', fontWeight: 300, letterSpacing: '2px', lineHeight: 1 }}>{mins}:{secs}</span>
          <span style={{ fontSize: '10px', color: 'rgba(255,255,255,0.4)', marginTop: '4px', textTransform: 'uppercase', letterSpacing: '1px' }}>Deep Work</span>
        </div>
        <button 
          onClick={toggleTimer}
          style={{ 
            background: isActive ? 'rgba(255, 255, 255, 0.05)' : `rgba(162, 89, 255, 0.2)`, 
            border: `1px solid ${isActive ? 'rgba(255,255,255,0.1)' : 'rgba(162, 89, 255, 0.4)'}`, 
            borderRadius: '100px', color: '#fff', padding: '10px 24px', fontSize: '12px', cursor: 'pointer', transition: 'all 0.2s', fontWeight: 500
          }}>
          {isActive ? 'Pause' : 'Start'}
        </button>
      </div>
    </div>
  );
}

function QuoteWidget() {
  const [quote, setQuote] = useState("The secret of getting ahead is getting started.");
  const [author, setAuthor] = useState("Mark Twain");

  useEffect(() => {
    const fetchQuote = async () => {
      try {
        const res = await fetch('https://dummyjson.com/quotes/random');
        const data = await res.json();
        if (data && data.quote) {
          setQuote(data.quote);
          setAuthor(data.author);
        }
      } catch (e) {
        console.error("Failed to fetch quote", e);
      }
    };

    fetchQuote();
    const interval = setInterval(fetchQuote, 600000); 
    return () => clearInterval(interval);
  }, []);

  return (
    <div className="dash-widget" style={{ 
      padding: '24px', 
      position: 'relative', 
      overflow: 'hidden',
      background: 'linear-gradient(135deg, rgba(255,255,255,0.06) 0%, rgba(255,255,255,0.01) 100%)',
      borderTop: '1px solid rgba(255,255,255,0.15)'
    }}>
      <Quote size={80} style={{ position: 'absolute', top: -15, left: -10, color: 'rgba(255,255,255,0.03)', transform: 'rotate(180deg)' }} />
      
      <div style={{ position: 'relative', zIndex: 1, display: 'flex', flexDirection: 'column', height: '100%', justifyContent: 'center' }}>
        <p style={{ 
          fontSize: '14px', 
          fontStyle: 'italic', 
          color: 'rgba(255,255,255,0.9)', 
          lineHeight: 1.5, 
          margin: '0 0 16px 0',
          textShadow: '0 2px 4px rgba(0,0,0,0.5)'
        }}>
          "{quote}"
        </p>
        <div style={{ display: 'flex', alignItems: 'center', gap: '8px', alignSelf: 'flex-end' }}>
          <div style={{ height: '1px', width: '20px', background: 'rgba(255,255,255,0.3)' }} />
          <span style={{ fontSize: '10px', color: 'rgba(255,255,255,0.5)', textTransform: 'uppercase', letterSpacing: '1px', fontWeight: 600 }}>
            {author}
          </span>
        </div>
      </div>
    </div>
  );
}
export function Dashboard({ accent, urlInput, setUrlInput, handleNavigate, onSiteClick, tabs, profile }: DashboardProps) {
  const inputRef = useRef<HTMLInputElement>(null);
  const bgInputRef = useRef<HTMLInputElement>(null);
  const [greeting, setGreeting] = useState("Good evening");
  const [timeString, setTimeString] = useState("");
  const [dateString, setDateString] = useState("");
  const [customBg, setCustomBg] = useState<string | null>(
    "https://images.unsplash.com/photo-1462331940025-496dfbfc7564?q=80&w=2048&auto=format&fit=crop"
  );
  useEffect(() => { 
    inputRef.current?.focus(); 
    
    const updateTime = () => {
      const now = new Date();
      const hour = now.getHours();
      
      if (hour < 12) setGreeting("Good morning");
      else if (hour < 18) setGreeting("Good afternoon");
      else setGreeting("Good evening");

      setTimeString(now.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' }));
      setDateString(now.toLocaleDateString([], { weekday: 'long', month: 'long', day: 'numeric' }));
    };

    updateTime(); 
    const intervalId = setInterval(updateTime, 1000); 
    
    return () => clearInterval(intervalId); 
  }, []);

  const handleBgUpload = (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (file) {
      const reader = new FileReader();
      reader.onload = (event) => setCustomBg(event.target?.result as string);
      reader.readAsDataURL(file);
    }
  };

  return (
    <div className="dash-layout no-scrollbar">
      
      <input type="file" accept="image/*" ref={bgInputRef} onChange={handleBgUpload} style={{ display: 'none' }} />
      
      <button className="bg-change-btn" onClick={() => bgInputRef.current?.click()} title="Change Wallpaper">
        <ImageIcon size={16} />
      </button>

      {customBg ? (
        <div className="custom-bg-layer" style={{ backgroundImage: `url(${customBg})` }} />
      ) : (
        <>
          <div className="css-planet-container" />
          <div className="css-horizon-glow" />
        </>
      )}

      <div className="dash-main-col">
        <div className="dash-header" style={{ textShadow: '0 4px 24px rgba(0,0,0,0.8)' }}>
          <h1>
            {greeting}, <span style={{ color: accent, fontWeight: 400 }}>Ashmit</span>
            <Sparkles size={24} style={{ color: accent, display: 'inline', marginLeft: '8px', verticalAlign: 'middle', opacity: 0.8, filter: 'drop-shadow(0 0 8px rgba(0,0,0,0.5))' }} />
          </h1>
          <p style={{ marginTop: '8px', letterSpacing: '2px', textShadow: '0 2px 10px rgba(0,0,0,0.8)' }}>
            {timeString} &bull; {dateString}
          </p>
        </div>

        <div className="dash-search-wrapper">
          <div className="dash-search">
            <Search size={16} style={{ color: 'rgba(255,255,255,0.5)' }} />
            <input 
              ref={inputRef} 
              value={urlInput} 
              onChange={e => setUrlInput(e.target.value)} 
              onKeyDown={handleNavigate} 
              placeholder="Search the web or type a URL..." 
              spellCheck={false} 
            />
            {urlInput && (
              <button style={{ background: accent, border: 'none', borderRadius: '50%', width: '28px', height: '28px', display: 'flex', alignItems: 'center', justifyContent: 'center', cursor: 'pointer', transition: 'transform 0.2s' }}>
                <ArrowRight size={14} color="#000" strokeWidth={3} />
              </button>
            )}
          </div>
        </div>

        <div className="dash-sites">
          {QUICK_SITES.map((site, i) => (
            <button key={i} className="dash-site-btn" onClick={() => site.url && onSiteClick(site.url)}>
              <div className="dash-site-icon">
                {site.isAdd ? (
                  <span style={{ color: 'rgba(255,255,255,0.4)', fontSize: '24px', fontWeight: 300 }}>+</span>
                ) : (
                  <img src={faviconUrl(site.url) ?? ''} alt={site.name} className="site-favicon" />
                )}
              </div>
              <span className="dash-site-name">{site.name}</span>
            </button>
          ))}
        </div>

        <div className="dash-widget-row">
          <div className="dash-widget">
            <h3 className="widget-title">Continue Where You Left Off <ArrowRight size={12} /></h3>
            <div className="recent-list">
              {tabs.length > 0 ? tabs.slice(-5).reverse().map(tab => (
                <div key={tab.id} className="recent-item" onClick={() => onSiteClick(tab.url)}>
                  <img src={faviconUrl(tab.url) ?? ''} alt="" onError={e => { (e.currentTarget as HTMLImageElement).style.display = 'none'; }} />
                  <div className="recent-text">
                    <strong>{tab.title || cleanUrl(tab.url)}</strong>
                    <span>{cleanUrl(tab.url)}</span>
                  </div>
                </div>
              )) : (
                <div style={{ textAlign: 'center', color: 'rgba(255,255,255,0.3)', marginTop: '40px', fontSize: '11px' }}>No recent tabs</div>
              )}
            </div>
          </div>

          <SylvaCompanion />
        </div>
      </div>

      <div className="dash-right-col">
        {profile === 'general' && (
          <div className="dash-widget" style={{ padding: '24px' }}>
            <h3 className="widget-title" style={{ marginBottom: '12px' }}>Weather</h3>
            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
              <div>
                <div style={{ display: 'flex', alignItems: 'center', gap: '8px' }}>
                  <Sun size={28} color="#FFD700" />
                  <span style={{ fontSize: '28px', color: '#fff', fontWeight: 300 }}>24°C</span>
                </div>
                <span style={{ fontSize: '10px', color: 'rgba(255,255,255,0.5)', marginTop: '6px', display: 'block' }}>Partly Cloudy • Roorkee</span>
              </div>
              <div style={{ display: 'flex', gap: '12px', color: 'rgba(255,255,255,0.4)' }}>
                 <div style={{ display: 'flex', flexDirection: 'column', alignItems: 'center', gap: '6px' }}><span style={{fontSize: '9px'}}>Wed</span><CloudRain size={12}/></div>
                 <div style={{ display: 'flex', flexDirection: 'column', alignItems: 'center', gap: '6px' }}><span style={{fontSize: '9px'}}>Thu</span><Sun size={12}/></div>
              </div>
            </div>
          </div>
        )}

        {(profile === 'general' || profile === 'adhd') && <FocusTimer/>}
        
        {profile === 'general' && <QuoteWidget />}

        {profile === 'general' && (
          <div className="dash-widget" style={{ padding: '24px' }}>
            <h3 className="widget-title">Daily Insights <ArrowRight size={12} /></h3>
            <div style={{ display: 'flex', flexDirection: 'column', gap: '16px', marginTop: '10px' }}>
              <div style={{ display: 'flex', gap: '12px', alignItems: 'center' }}>
                <Activity size={16} color="rgba(255,255,255,0.4)" />
                <span style={{ fontSize: '11px', color: 'rgba(255,255,255,0.7)' }}>Focus time increased by 32% compared to yesterday</span>
              </div>
            </div>
          </div>
        )}
      </div>
    </div>
  );
}