import type { PendingInfo } from '../types';

interface AskBlockProps {
  pending: PendingInfo;
  onAnswer?: (answer: string) => void;
}

export function AskBlock({ pending, onAnswer }: AskBlockProps) {
  return (
    <div className="ask-block">
      {pending.question && (
        <div className="ask-question">{pending.question}</div>
      )}
      {pending.options.length > 0 && onAnswer ? (
        <div className="ask-options">
          {pending.options.map((opt, i) => (
            <button
              key={i}
              className="ask-option-btn"
              onClick={() => onAnswer(opt)}
            >
              {opt}
            </button>
          ))}
        </div>
      ) : pending.options.length > 0 ? (
        <div className="ask-options-preview">
          {pending.options.map((opt, i) => (
            <span key={i} className="ask-option-preview">{opt}</span>
          ))}
        </div>
      ) : null}
      {!onAnswer && <div className="ask-terminal-hint">↩ Answer in terminal</div>}
    </div>
  );
}
