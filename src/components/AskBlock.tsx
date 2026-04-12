import { buildUpdatedInput, type PendingInfo } from '../types';

interface AskBlockProps {
  pending: PendingInfo;
  onAnswer?: (updatedInput: Record<string, unknown>) => void;
  onTerminal?: () => void;
}

export function AskBlock({ pending, onAnswer, onTerminal }: AskBlockProps) {
  const questions = pending.questions_payload ?? [];
  const firstQ = questions[0];

  // Multiple questions or no structured data — fall back to terminal-only display
  if (!firstQ || questions.length > 1) {
    return (
      <div className="ask-block">
        {pending.question && <div className="ask-question">{pending.question}</div>}
        <div className="ask-terminal-hint" onClick={onTerminal}>
          ↩ Answer in terminal
        </div>
      </div>
    );
  }

  const handleSelect = (optionLabel: string) => {
    if (!onAnswer) return;
    const updatedInput = buildUpdatedInput(questions, { [firstQ.question]: optionLabel });
    onAnswer(updatedInput);
  };

  return (
    <div className="ask-block">
      {firstQ.header && <div className="ask-header">{firstQ.header}</div>}
      <div className="ask-question">{firstQ.question}</div>

      {firstQ.options.length > 0 && (
        <div className="ask-options">
          {firstQ.options.map((opt, i) => (
            <button
              key={i}
              className="ask-option-btn"
              onClick={() => handleSelect(opt.label)}
              title={opt.description ?? undefined}
            >
              <span className="ask-option-label">{opt.label}</span>
              {opt.description && (
                <span className="ask-option-desc">{opt.description}</span>
              )}
            </button>
          ))}
        </div>
      )}

      <div className="ask-terminal-hint" onClick={onTerminal}>
        ↩ Answer in terminal
      </div>
    </div>
  );
}
