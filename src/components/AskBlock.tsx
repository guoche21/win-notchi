import type { PendingInfo } from '../types';

interface AskBlockProps {
  pending: PendingInfo;
  onAnswer: (answer: string) => void;
}

export function AskBlock({ pending, onAnswer }: AskBlockProps) {
  return (
    <div className="ask-block">
      {pending.question && (
        <div className="ask-question">{pending.question}</div>
      )}
      <div className="ask-options">
        {pending.options.map((opt, i) => (
          <button key={i} className="ask-option" onClick={() => onAnswer(opt)}>
            {opt}
          </button>
        ))}
        {pending.options.length === 0 && (
          <button className="ask-option" onClick={() => onAnswer('ok')}>OK</button>
        )}
      </div>
    </div>
  );
}
