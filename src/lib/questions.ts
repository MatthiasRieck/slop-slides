// The questions the agent asks the user in the chat (see src-tauri/src/questions.rs).

export interface Question {
  question: string;
  /** The id of the slide it is about; null when it is about none. */
  slide: string | null;
  /** What to pick from; empty for a question answered in the user's own words. */
  options: { label: string; description: string | null }[];
  multiSelect: boolean;
}

/** What the user answers: for each question what was picked and written, nothing for one left out. */
export type QuestionReply = { kind: "answered"; answers: string[][] } | { kind: "skipped" };

/** What the user has picked and is writing for a question. */
export interface AnswerDraft {
  picked: string[];
  text: string;
}

export const NO_ANSWER: AnswerDraft = { picked: [], text: "" };

/** `draft` with the option `label` picked or let go; of a question with one answer, what was written goes. */
export function pickOption(question: Question, draft: AnswerDraft, label: string): AnswerDraft {
  if (!question.multiSelect) return { picked: [label], text: "" };
  const picked = draft.picked.includes(label) ? draft.picked.filter((l) => l !== label) : [...draft.picked, label];
  return { ...draft, picked };
}

/** `draft` with `text` written; of a question with one answer, it takes the place of what was picked. */
export function writeAnswer(question: Question, draft: AnswerDraft, text: string): AnswerDraft {
  return { picked: question.multiSelect || !text.trim() ? draft.picked : [], text };
}

/** What `draft` answers `question` with: the options picked, in their order, then what was written. */
export function answerOf(question: Question, draft: AnswerDraft): string[] {
  const picked = question.options.map((o) => o.label).filter((label) => draft.picked.includes(label));
  const text = draft.text.trim();
  return text ? [...picked, text] : picked;
}
