// The chat's messages as the chat shows them, the helpers that settle them, and saving them.
import { api } from "../lib/api";
import type { PlacedComment } from "../lib/comments";
import { type ContextUsage, latestContext } from "../lib/context";
import type { EditElement } from "../lib/editTools";
import { memoizeLast } from "../lib/memo";
import type { Provider } from "../lib/models";
import type { Approval } from "../lib/permissions";
import type { Question } from "../lib/questions";
import type { AppState, AppStore } from "./types";

export type ChatPart =
  | { kind: "approval"; approval: Approval; status: "pending" | "resolved" | "expired" }
  | { kind: "approvalReview"; id: string; status: string; detail: string | null }
  | {
      kind: "questions";
      id: string;
      /** The deck the questions' slides are in, relative to the workspace folder. */
      path: string;
      questions: Question[];
      /** `expired`: closed without an answer. */
      status: "pending" | "answered" | "skipped" | "expired";
      /** What each was answered with, once answered. */
      answers?: string[][];
    }
  | { kind: "text"; text: string }
  | {
      kind: "tool";
      id: string;
      name: string;
      input: Record<string, unknown>;
      status: "running" | "done" | "error";
      /** What the tool gave back, as text; absent while it runs, when it gave nothing, and in chats saved before it was kept. */
      output?: string | null;
      /** Absolute paths, in the chat's session, of the images the tool gave back; absent when it gave none. */
      images?: string[];
    };

export interface UserMessage {
  id: string;
  role: "user";
  text: string;
  slide: string | null;
  attachments: string[];
  /** The user drew on the slide before sending; absent in chats saved before sketches. */
  sketch?: Sketch | null;
  /** The comments on slides sent along; absent in chats saved before comments. */
  comments?: PlacedComment[];
  /** Absolute path of a screenshot of the slide sent along (for tidying hand edits). */
  screenshot?: string | null;
  /** The element on the slide the message is about. */
  element?: EditElement | null;
  /** Set when the message ran a command instead of prompting the agent. */
  command?: "compact";
  /** The deck changes of its turn were undone, and the chat kept it. */
  reverted?: boolean;
  createdAt: number;
}

/** What the agent is told about a drawing on the current slide. */
export interface Sketch {
  /** Absolute path of the slide screenshot with the drawing (in the deck's session); null if it failed. */
  image: string | null;
  /** The marked area in slide pixels. */
  bounds: { left: number; top: number; right: number; bottom: number };
}

export interface AssistantMessage {
  id: string;
  role: "assistant";
  parts: ChatPart[];
  status: "streaming" | "done" | "interrupted" | "error";
  thinking: boolean;
  error: string | null;
  costUsd: number | null;
  durationMs: number | null;
  /** The provider that wrote this reply; absent in chats saved before it was recorded. */
  provider?: Provider;
  /** How full the provider's context was after this reply, as far as it was reported. */
  context?: ContextUsage | null;
  /** The agent is summarizing the conversation. */
  compacting?: boolean;
  /** The conversation was summarized during this reply. */
  compacted?: boolean;
  createdAt: number;
}

export type ChatMessage = UserMessage | AssistantMessage;

/** What goes along with a chat message. */
export interface SendOptions {
  includeSlide: boolean;
  attachments: string[];
  screenshot?: string;
  element?: EditElement;
  /** The slide it is about, when not the one selected now (a queued message keeps its own). */
  slide?: string | null;
}

/** A message waiting for the agent's turn to end (see `ChatSlice.queue`). */
export interface QueuedMessage {
  id: string;
  text: string;
  options: SendOptions;
  /**
   * A message already made ready for the agent (its sketch shot, its comments taken), which a
   * steer could not get into the turn; it goes out as it is.
   */
  ready?: ReadyMessage;
}

/** A user's message and the prompt that tells the agent about it. */
export interface ReadyMessage {
  user: UserMessage;
  prompt: string;
}

export const newId = () => crypto.randomUUID();

/** A reply of `provider` that has just started. */
export function newReply(provider: Provider): AssistantMessage {
  return {
    id: newId(),
    role: "assistant",
    parts: [],
    status: "streaming",
    thinking: true,
    error: null,
    costUsd: null,
    durationMs: null,
    provider,
    createdAt: Date.now(),
  };
}

/** `parts` with what still waits for the user (approvals, questions) closed. */
export function expireRequests(parts: ChatPart[]): ChatPart[] {
  return parts.map((p) =>
    (p.kind === "approval" || p.kind === "questions") && p.status === "pending" ? { ...p, status: "expired" } : p,
  );
}

/** What a reply waits for the user for: an approval (which comes first), or an answer. */
export function awaitedOf(message: ChatMessage | undefined): "approval" | "question" | null {
  if (message?.role !== "assistant") return null;
  const pending = (kind: ChatPart["kind"]) =>
    message.parts.some((p) => p.kind === kind && "status" in p && p.status === "pending");
  return pending("approval") ? "approval" : pending("questions") ? "question" : null;
}

/** A reply's state once its part of the turn is over: nothing in it is still going on. */
export function settleReply(m: AssistantMessage): Partial<AssistantMessage> {
  return {
    thinking: false,
    compacting: false,
    parts: expireRequests(m.parts).map((p) =>
      p.kind === "tool" && p.status === "running" ? { ...p, status: "done" } : p,
    ),
  };
}

/** A transcript saved mid-turn (app quit) cannot resume streaming. */
export function settleInterrupted(message: ChatMessage): ChatMessage {
  if (message.role !== "assistant") return message;
  return {
    ...message,
    ...(message.status === "streaming" ? { status: "interrupted" as const, thinking: false, compacting: false } : {}),
    parts: expireRequests(message.parts),
  };
}

/**
 * The user's message a retry sends again: the one the chat's last reply answered, when that reply
 * failed or was stopped. Null when there is nothing to retry.
 */
export function retryTarget(messages: readonly ChatMessage[]): UserMessage | null {
  const reply = messages.at(-1);
  const asked = messages.at(-2);
  if (reply?.role !== "assistant" || asked?.role !== "user") return null;
  return reply.status === "error" || reply.status === "interrupted" ? asked : null;
}

/** What went along with `message`, to send it again as it was. */
export function sendOptionsOf(message: UserMessage): SendOptions {
  return {
    includeSlide: message.slide !== null,
    slide: message.slide,
    attachments: message.attachments,
    ...(message.screenshot && { screenshot: message.screenshot }),
    ...(message.element && { element: message.element }),
  };
}

/** The text of the user's newest message that was not a command; null when there is none. */
export function lastSentText(messages: readonly ChatMessage[]): string | null {
  const last = messages.findLast((m) => m.role === "user" && !m.command);
  return last?.role === "user" ? last.text : null;
}

const contextIn = memoizeLast(latestContext);

/**
 * How full the selected provider's context is, as its newest reply in the chat says; null until
 * it reports. A selector: asked on every update of the store, it looks through the messages
 * only when they or the provider changed, as a provider that reports nothing has it look at
 * every one of them.
 */
export function chatContext(state: Pick<AppState, "messages" | "selection">): ContextUsage | null {
  return contextIn(state.messages, state.selection.provider);
}

/** Saves the chat as it is now to its session. */
export function persistChat(app: AppStore) {
  const { chatKey, messages } = app.getState();
  if (chatKey) void api.saveChat(chatKey, messages);
}
