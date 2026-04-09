import type { PendingInfo } from '../types';

interface AskBlockProps {
  pending: PendingInfo;
}

export function AskBlock({ pending }: AskBlockProps) {
  return (
    <div className="ask-block">
      {pending.question && (
        <div className="ask-question">{pending.question}</div>
      )}
      {pending.options.length > 0 && (
        <div className="ask-options-preview">
          {pending.options.map((opt, i) => (
            <span key={i} className="ask-option-preview">{opt}</span>
          ))}
        </div>
      )}
      <div className="ask-terminal-hint">↩ Answer in terminal</div>
    </div>
  );
}
