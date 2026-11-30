import { CircleHelp, Presentation } from "lucide-react";
import { memo, useId, useRef, useState } from "react";

import { Alert, AlertDescription } from "@/components/ui/alert";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Field, FieldContent, FieldDescription, FieldLabel } from "@/components/ui/field";
import { Input } from "@/components/ui/input";
import { Item, ItemContent, ItemFooter, ItemMedia, ItemTitle } from "@/components/ui/item";
import { RadioGroup, RadioGroupItem } from "@/components/ui/radio-group";
import { errorMessage } from "../../lib/api";
import { type AnswerDraft, answerOf, NO_ANSWER, pickOption, type Question, writeAnswer } from "../../lib/questions";
import { slideNumber } from "../../lib/slideNumbers";
import { cn } from "../../lib/utils";
import { type ChatPart, useApp } from "../../store";
import { questionSlide } from "../../store/questions";

type QuestionsPart = Extract<ChatPart, { kind: "questions" }>;

/**
 * The agent's questions, in the transcript. While it waits for them they stand out and are read
 * out; one about a slide of the open deck shows that slide when pressed. They are answered
 * together, by picking and in the user's own words, or skipped. Afterwards each has its answer
 * beneath it. Like the rest of a reply, it renders again only when its part is another.
 */
export const QuestionCard = memo(function QuestionCard({ part }: { part: QuestionsPart }) {
  const running = useApp((s) => s.running);
  const [drafts, setDrafts] = useState<Record<number, AnswerDraft>>({});
  const [submitted, setSubmitted] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const sending = useRef(false);
  const open = part.status === "pending" && running;
  const answers = part.questions.map((question, i) => answerOf(question, drafts[i] ?? NO_ANSWER));
  const answerable = answers.some((answer) => answer.length > 0);

  const reply = async (kind: "answered" | "skipped") => {
    if (!open || sending.current) return;
    sending.current = true;
    setSubmitted(true);
    setError(null);
    try {
      await useApp.getState().replyToQuestions(part.id, kind === "answered" ? { kind, answers } : { kind });
    } catch (e) {
      setError(errorMessage(e));
      setSubmitted(false);
    } finally {
      sending.current = false;
    }
  };

  return (
    <Item
      variant="outline"
      size="xs"
      render={
        <form
          aria-label="Question from the agent"
          onSubmit={(event) => {
            event.preventDefault();
            if (answerable) void reply("answered");
          }}
        />
      }
      className={cn("items-start p-3 text-xs", open && "border-primary/50 bg-primary/5")}
    >
      <ItemMedia variant="icon" className={cn(open && "text-primary")}>
        <CircleHelp className="size-3.5" />
      </ItemMedia>
      <ItemContent className="min-w-0 gap-4 group-data-[size=xs]/item:gap-4">
        {part.questions.map((question, i) => (
          <QuestionField
            // biome-ignore lint/suspicious/noArrayIndexKey: the questions of a request do not change
            key={i}
            part={part}
            question={question}
            open={open}
            disabled={submitted}
            draft={drafts[i] ?? NO_ANSWER}
            onDraft={(draft) => setDrafts((before) => ({ ...before, [i]: draft }))}
            answer={part.answers?.[i] ?? []}
          />
        ))}
      </ItemContent>
      {open ? (
        <ItemFooter className="flex-wrap justify-start">
          <Button type="submit" size="sm" disabled={!answerable || submitted}>
            {part.questions.length > 1 ? "Send answers" : "Send answer"}
          </Button>
          <Button
            variant="ghost"
            size="sm"
            tooltip="Leave it to the agent"
            disabled={submitted}
            onClick={() => void reply("skipped")}
            className="text-muted-foreground"
          >
            Skip
          </Button>
          <span className="flex-1" />
          <Button
            variant="link"
            size="xs"
            tooltip="Stop the agent's turn"
            onClick={() => useApp.getState().interrupt()}
            className="px-1 font-normal text-muted-foreground hover:text-foreground"
          >
            Stop
          </Button>
        </ItemFooter>
      ) : (
        part.status !== "answered" && (
          <ItemFooter aria-live="polite" className="justify-start text-muted-foreground">
            {part.status === "skipped" ? "Skipped" : "Question closed"}
          </ItemFooter>
        )
      )}
      {error && (
        <Alert variant="destructive" className="basis-full border-destructive/30 bg-destructive/10 text-xs">
          <AlertDescription className="whitespace-pre-wrap break-words text-xs text-destructive">
            {error}
          </AlertDescription>
        </Alert>
      )}
    </Item>
  );
});

/** One of the questions: its text, which shows the slide it is about, and what answers it. */
function QuestionField(props: {
  part: QuestionsPart;
  question: Question;
  open: boolean;
  disabled: boolean;
  draft: AnswerDraft;
  onDraft: (draft: AnswerDraft) => void;
  answer: string[];
}) {
  const { part, question, open, disabled, draft, onDraft } = props;
  const id = useId();
  // Null also when its slide is gone, or is another deck's: there is nothing to show then.
  const slide = useApp((s) => questionSlide(s, part.path, question.slide));
  const number = useApp((s) => slideNumber(s.deck, slide));
  const text = (
    <span
      id={id}
      role={open ? "status" : undefined}
      aria-live={open ? "assertive" : undefined}
      className="min-w-0 whitespace-pre-wrap break-words"
    >
      {question.question}
    </span>
  );
  const own = (
    <Input
      size="sm"
      aria-label={`Your own answer to: ${question.question}`}
      placeholder={question.options.length > 0 ? "Something else…" : "Your answer…"}
      value={draft.text}
      disabled={disabled}
      onChange={(event) => onDraft(writeAnswer(question, draft, event.target.value))}
    />
  );
  return (
    <div className="flex min-w-0 flex-col gap-2">
      <ItemTitle className="line-clamp-none w-full text-xs">
        {slide ? (
          <button
            type="button"
            title={`Show slide ${number}`}
            onClick={() => useApp.getState().showSlide(slide)}
            className="flex w-full min-w-0 flex-wrap items-center gap-x-2 gap-y-1 rounded-sm text-left hover:text-primary focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring"
          >
            {text}
            <span className="flex shrink-0 items-center gap-1 font-normal text-primary">
              <Presentation aria-hidden className="size-3" />
              Slide {number}
            </span>
          </button>
        ) : (
          <span className="selectable min-w-0">{text}</span>
        )}
      </ItemTitle>
      {!open ? (
        part.status === "answered" && (
          <p className="selectable whitespace-pre-wrap break-words text-muted-foreground">
            {props.answer.join(", ") || "No answer"}
          </p>
        )
      ) : (
        <>
          {question.options.length > 0 &&
            (question.multiSelect ? (
              <fieldset aria-labelledby={id} className="grid w-full gap-2">
                {question.options.map((option) => (
                  <OptionField key={option.label} option={option}>
                    {(labelled) => (
                      <Checkbox
                        {...labelled}
                        checked={draft.picked.includes(option.label)}
                        disabled={disabled}
                        onCheckedChange={() => onDraft(pickOption(question, draft, option.label))}
                      />
                    )}
                  </OptionField>
                ))}
              </fieldset>
            ) : (
              <RadioGroup
                aria-labelledby={id}
                value={draft.picked[0] ?? ""}
                disabled={disabled}
                onValueChange={(label) => onDraft(pickOption(question, draft, label as string))}
              >
                {question.options.map((option) => (
                  <OptionField key={option.label} option={option}>
                    {(labelled) => <RadioGroupItem {...labelled} value={option.label} />}
                  </OptionField>
                ))}
              </RadioGroup>
            ))}
          {own}
        </>
      )}
    </div>
  );
}

/** An option under its label, with what it means; `children` is the control that picks it. */
function OptionField(props: {
  option: Question["options"][number];
  children: (labelled: { id: string; "aria-labelledby": string; "aria-describedby"?: string }) => React.ReactNode;
}) {
  const { label, description } = props.option;
  const id = useId();
  return (
    <Field orientation="horizontal" className="items-start">
      {props.children({
        id,
        "aria-labelledby": `${id}-label`,
        ...(description && { "aria-describedby": `${id}-description` }),
      })}
      <FieldContent>
        <FieldLabel id={`${id}-label`} htmlFor={id} className="text-xs font-normal">
          {label}
        </FieldLabel>
        {description && (
          <FieldDescription id={`${id}-description`} className="text-xs">
            {description}
          </FieldDescription>
        )}
      </FieldContent>
    </Field>
  );
}
