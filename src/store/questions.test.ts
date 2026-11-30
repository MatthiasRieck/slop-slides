import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { applyReplyEvent } from "./agentEvents";
import { chatAttention } from "./attention";
import { type AssistantMessage, type ChatPart, settleInterrupted } from "./messages";
import { isAskedAbout, questionSlide } from "./questions";
import { FLASH_MS } from "./slides";
import { assistantMessage, backend, calls, DECK, freshStore, resetBackend, userMessage } from "./testing";

beforeEach(resetBackend);
afterEach(() => vi.useRealTimers());

const workspace = { path: "/decks/talk", name: "talk" };
const deck = { ...DECK, id: "/decks/talk/deck.html" };
const questions = [{ question: "Keep it?", slide: "intro", options: [], multiSelect: false }];
const asked = { type: "questionsAsked" as const, id: "q1", path: "deck.html", questions };
const pending: ChatPart = { kind: "questions", id: "q1", path: "deck.html", questions, status: "pending" };
const chat = { messages: [], provider: "claude" as const };
const reply = (parts: ChatPart[] = [pending]): AssistantMessage => ({
  ...assistantMessage({ parts }),
  status: "streaming",
});

describe("the agent's questions in a reply", () => {
  it("are asked, and closed when nobody waits for the answer any more", () => {
    const m = applyReplyEvent(reply([]), asked, chat);
    expect(m.parts).toEqual([pending]);
    expect(m.thinking).toBe(false);
    const closed = applyReplyEvent(m, { type: "questionsClosed", id: "q1" }, chat);
    expect(closed.parts).toEqual([{ ...pending, status: "expired" }]);
  });

  it("stay answered when they close after that, and are closed in an interrupted chat", () => {
    const answered: ChatPart = { ...pending, status: "answered", answers: [["Yes"]] };
    expect(applyReplyEvent(reply([answered]), { type: "questionsClosed", id: "q1" }, chat).parts).toEqual([answered]);
    expect(settleInterrupted(reply())).toMatchObject({ parts: [{ status: "expired" }] });
    expect(settleInterrupted(reply([answered]))).toMatchObject({ parts: [answered] });
  });

  it("want the user's attention", () => {
    expect(chatAttention({ messages: [reply()], running: true })).toBe("question");
    expect(chatAttention({ messages: [reply([])], running: true })).toBe("working");
  });
});

describe("replying to questions", () => {
  it.each([
    [
      { kind: "answered" as const, answers: [["Yes"]] },
      { status: "answered", answers: [["Yes"]] },
    ],
    [{ kind: "skipped" as const }, { status: "skipped" }],
  ])("sends %j and keeps it in the chat", async (answer, kept) => {
    const useApp = await freshStore();
    // Closed already by the time the reply is confirmed, in a reply that is not the last any more.
    const before = reply([{ ...pending, status: "expired" }]);
    useApp.setState({ chatKey: "talk", running: true, messages: [before, userMessage("And"), reply([])] });
    await useApp.getState().replyToQuestions("q1", answer);
    expect(calls("respond_question")).toEqual([{ chat: "talk", id: "q1", reply: answer }]);
    expect(useApp.getState().messages[0]).toMatchObject({ parts: [{ id: "q1", ...kept }] });
    expect(calls("save_chat")).toHaveLength(1);
  });

  it("leaves them as they are when the reply does not get through", async () => {
    const useApp = await freshStore();
    useApp.setState({ chatKey: "talk", running: true, messages: [reply()] });
    backend({
      respond_question: () => {
        throw new Error("gone");
      },
    });
    await expect(useApp.getState().replyToQuestions("q1", { kind: "skipped" })).rejects.toThrow("gone");
    expect(useApp.getState().messages[0]).toMatchObject({ parts: [pending] });
  });

  it("a message sent meanwhile goes into the turn rather than wait for it", async () => {
    const useApp = await freshStore();
    useApp.setState({ chatKey: "talk", running: true, messages: [reply()] });
    backend({ steer_agent: () => true });
    await useApp.getState().send("Drop it", { includeSlide: false, attachments: [] });
    expect(calls("steer_agent")).toHaveLength(1);
    expect(useApp.getState().queue).toEqual([]);
  });
});

describe("the slide a question is about", () => {
  it("is one of the open deck", () => {
    expect(questionSlide({ deck, workspace }, "deck.html", "intro")).toBe("intro");
    expect(questionSlide({ deck, workspace }, "deck.html", "gone")).toBeNull();
    expect(questionSlide({ deck, workspace }, "other/deck.html", "intro")).toBeNull();
    expect(questionSlide({ deck, workspace }, "deck.html", null)).toBeNull();
    expect(questionSlide({ deck: null, workspace }, "deck.html", "intro")).toBeNull();
  });

  it("is marked for as long as the question waits", () => {
    const state = { deck, workspace, messages: [reply()] };
    expect(isAskedAbout(state, "intro")).toBe(true);
    expect(isAskedAbout(state, "outro")).toBe(false);
    expect(isAskedAbout({ ...state, messages: [reply([{ ...pending, status: "answered" }])] }, "intro")).toBe(false);
    expect(isAskedAbout({ ...state, messages: [] }, "intro")).toBe(false);
  });

  it("is selected and highlighted for a moment, the newest for its whole moment", async () => {
    const useApp = await freshStore();
    vi.useFakeTimers();
    useApp.setState({ deck });
    useApp.getState().showSlide("outro");
    vi.advanceTimersByTime(FLASH_MS - 1);
    useApp.getState().showSlide("intro");
    vi.advanceTimersByTime(FLASH_MS - 1);
    expect(useApp.getState()).toMatchObject({ selected: "intro", flashed: "intro" });
    vi.advanceTimersByTime(1);
    expect(useApp.getState().flashed).toBeNull();
  });
});
