// What the agent needs from the user while the chat is out of sight, for the marks on the
// sidebar's toggle and on the Chat tab.
import { memoizeLast } from "../lib/memo";
import { awaitedOf } from "./messages";
import type { AppState } from "./types";

/** Why the chat wants a look: the agent waits for an approval or an answer, or its turn is running. */
export type ChatAttention = "approval" | "question" | "working";

/** What the chat on show is up to that the user may want to know of; null when it is at rest. */
export function chatAttention(state: Pick<AppState, "messages" | "running">): ChatAttention | null {
  const awaited = awaits(state.messages);
  if (awaited) return awaited;
  return state.running ? "working" : null;
}

/**
 * What the agent's last reply waits for the user for. The marks ask on every update of the
 * store; the messages are looked through only when they changed.
 */
const awaits = memoizeLast((messages: AppState["messages"]) =>
  awaitedOf(messages.findLast((message) => message.role === "assistant")),
);

/** Whether the chat is on show: the sidebar is open on its tab. */
export function chatVisible(state: Pick<AppState, "sidebarOpen" | "sidebarTab">): boolean {
  return state.sidebarOpen && state.sidebarTab === "chat";
}

/** What the chat wants a look for while it is out of sight; null when it is on show or at rest. */
export function hiddenChatAttention(state: AppState): ChatAttention | null {
  return chatVisible(state) ? null : chatAttention(state);
}
