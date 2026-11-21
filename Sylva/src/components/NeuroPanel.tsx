import { Ghost, X, CheckCircle2, ChevronRight, Play } from "lucide-react";
import ReactMarkdown from 'react-markdown';

type NeuroPanelProps = {
  isThinking: boolean;
  neuroReport: string | null;
  engineStatus: string;
  accent: string;
  statusLabel: Record<string, string>;
  onClose: () => void;
  onConfirm: () => void;
};

export function NeuroPanel({ isThinking, neuroReport, engineStatus, accent, statusLabel, onClose, onConfirm }: NeuroPanelProps) {
  if (!isThinking && neuroReport === null) return null;

  return (
    <div className="neuro-panel">
      <div className="neuro-header">
        <div className="neuro-title">
          <Ghost size={16} strokeWidth={1.5} className={engineStatus !== 'idle' ? 'pulse' : ''} style={{ color: accent }} />
          <span className="neuro-label">{statusLabel[engineStatus]}</span>
        </div>
        <button className="neuro-close" onClick={onClose}><X size={14} strokeWidth={2} /></button>
      </div>
      <div className="neuro-body">
        {isThinking ? (
          <div className="neuro-loading">
            <div className="spinner" style={{ borderTopColor: accent }} />
            <p className="neuro-loading-text">{engineStatus === 'extracting' ? 'Reading page…' : 'Analyzing…'}</p>
          </div>
        ) : (
          <div style={{ display: 'flex', flexDirection: 'column', height: '100%' }}>
            {/* Reasoning Steps */}
            <div style={{ marginBottom: '16px', background: 'rgba(255,255,255,0.03)', borderRadius: '8px', padding: '12px', border: '1px solid rgba(255,255,255,0.05)' }}>
              <div style={{ fontSize: '11px', textTransform: 'uppercase', letterSpacing: '0.1em', color: 'rgba(255,255,255,0.4)', marginBottom: '8px', display: 'flex', alignItems: 'center', gap: '4px' }}>
                <ChevronRight size={12} /> Reasoning Steps
              </div>
              <div style={{ display: 'flex', flexDirection: 'column', gap: '8px', fontSize: '12px', color: 'rgba(255,255,255,0.7)' }}>
                <div style={{ display: 'flex', gap: '8px', alignItems: 'center' }}><CheckCircle2 size={12} color={accent} /> <span>Extracted main context</span></div>
                <div style={{ display: 'flex', gap: '8px', alignItems: 'center' }}><CheckCircle2 size={12} color={accent} /> <span>Identified core entities</span></div>
                <div style={{ display: 'flex', gap: '8px', alignItems: 'center' }}><Play size={12} color="rgba(255,255,255,0.3)" /> <span>Synthesizing response</span></div>
              </div>
            </div>

            <div style={{ flex: 1, overflowY: 'auto' }}>
              <ReactMarkdown
            components={{
              h1: ({ children }) => <h1 className="md-h1">{children}</h1>,
              h2: ({ children }) => <h2 className="md-h2">{children}</h2>,
              h3: ({ children }) => <h3 className="md-h3">{children}</h3>,
              p: ({ children }) => <p className="md-p">{children}</p>,
              ul: ({ children }) => <ul className="md-ul">{children}</ul>,
              li: ({ children }) => (
                <li className="md-li">
                  <span className="md-bullet" style={{ color: accent }}>–</span>
                  <span>{children}</span>
                </li>
              ),
              strong: ({ children }) => <strong className="md-strong">{children}</strong>,
              code: ({ children }) => <code className="md-code">{children}</code>,
              hr: () => <hr className="md-hr" />,
              blockquote: ({ children }) => (
                <blockquote className="md-bq" style={{ borderLeftColor: accent }}>{children}</blockquote>
              ),
            }}
          >
            {neuroReport ?? ''}
          </ReactMarkdown>
            </div>

            {/* Confirmation Gate */}
            {engineStatus === 'confirming' && (
              <div style={{ marginTop: '16px', paddingTop: '16px', borderTop: '1px solid rgba(255,255,255,0.1)', display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                <div style={{ fontSize: '12px', color: 'rgba(255,255,255,0.8)' }}>Proceed with extraction?</div>
                <div style={{ display: 'flex', gap: '8px' }}>
                  <button onClick={onClose} style={{ background: 'transparent', border: '1px solid rgba(255,255,255,0.2)', color: 'rgba(255,255,255,0.8)', padding: '6px 12px', borderRadius: '6px', fontSize: '12px', cursor: 'pointer' }}>Cancel</button>
                  <button onClick={onConfirm} style={{ background: accent, border: 'none', color: '#000', padding: '6px 12px', borderRadius: '6px', fontSize: '12px', fontWeight: 500, cursor: 'pointer' }}>Confirm</button>
                </div>
              </div>
            )}
          </div>
        )}
      </div>
    </div>
  );
}