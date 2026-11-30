import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it } from "vitest";

import { type AssistantMessage, type ChatPart, useApp } from "../../store";
import { DECK_HTML, deckFor } from "../../test/fixtures";
import { invoke } from "../../test/tauri";
import { AssistantBlock } from "./AssistantBlock";

type Questions = Extract<ChatPart, { kind: "questions" }>;

const part = (patch: Partial<Questions> = {}): Questions => ({
  kind: "questions",
  id: "q1",
  path: "deck.html",
  status: "pending",
  questions: [
    {
      question: "Keep the closing?",
      slide: "outro",
      multiSelect: false,
      options: [
        { label: "Keep", description: "As it is" },
        { label: "Drop", description: null },
      ],
    },
  ],
  ...patch,
});
const reply = (p: Questions): AssistantMessage => ({
  id: "a1",
  role: "assistant",
  parts: [p],
  status: "streaming",
  thinking: false,
  error: null,
  costUsd: null,
  durationMs: null,
  createdAt: 0,
});

/** The last reply of the chat, as the store has it. */
function Reply() {
  const message = useApp((s) => s.messages[0] as AssistantMessage);
  return <AssistantBlock message={message} retry={false} />;
}
const show = (p = part()) => {
  useApp.setState({ messages: [reply(p)] });
  return render(<Reply />);
};
const send = () => screen.getByRole("button", { name: /^Send answer/ }) as HTMLButtonElement;
const sent = () => invoke.mock.calls.filter(([command]) => command === "respond_question").map(([, args]) => args);

beforeEach(() => {
  invoke.mockReset().mockResolvedValue(undefined);
  useApp.setState({
    workspace: { path: "/decks/talk", name: "talk" },
    chatKey: "talk",
    deck: deckFor(DECK_HTML),
    selected: "intro",
    flashed: null,
    running: true,
  });
});

describe("a question of the agent's", () => {
  it("is answered with the option picked, which stays beneath it", async () => {
    show();
    expect(send().disabled).toBe(true);
    const keep = screen.getByRole("radio", { name: "Keep", description: "As it is" });
    await userEvent.click(keep);
    await userEvent.click(send());
    expect(sent()).toEqual([{ chat: "talk", id: "q1", reply: { kind: "answered", answers: [["Keep"]] } }]);
    await waitFor(() => expect(screen.queryByRole("radio")).toBeNull());
    expect(screen.getByText("Keep")).toBeTruthy();
  });

  it("is answered in the user's own words, sent with Enter", async () => {
    show();
    const own = screen.getByRole("textbox", { name: "Your own answer to: Keep the closing?" });
    await userEvent.type(own, "Shorten it{Enter}");
    expect(sent()).toEqual([{ chat: "talk", id: "q1", reply: { kind: "answered", answers: [["Shorten it"]] } }]);
  });

  it("takes several options, and questions left out", async () => {
    const question = { ...part().questions[0]!, multiSelect: true };
    show(part({ questions: [question, { question: "What else?", slide: null, options: [], multiSelect: false }] }));
    await userEvent.click(screen.getByRole("checkbox", { name: "Drop" }));
    await userEvent.click(screen.getByRole("checkbox", { name: "Keep" }));
    expect(send().textContent).toBe("Send answers");
    await userEvent.click(send());
    expect(sent()).toMatchObject([{ reply: { answers: [["Keep", "Drop"], []] } }]);
    await screen.findByText("Keep, Drop");
    expect(screen.getByText("No answer")).toBeTruthy();
  });

  it("can be skipped, and the turn stopped", async () => {
    show();
    fireEvent.click(screen.getByRole("button", { name: "Skip" }));
    await screen.findByText("Skipped");
    expect(sent()).toMatchObject([{ reply: { kind: "skipped" } }]);
    act(() => useApp.setState({ messages: [reply(part({ id: "q2" }))] }));
    fireEvent.click(screen.getByRole("button", { name: "Stop" }));
    expect(invoke).toHaveBeenCalledWith("interrupt_agent", { id: "talk" });
  });

  it("says why the answer did not get through, and can be answered again", async () => {
    invoke.mockRejectedValueOnce("This question is no longer open.");
    show();
    await userEvent.click(screen.getByRole("radio", { name: "Drop" }));
    await userEvent.click(send());
    await screen.findByText("This question is no longer open.");
    expect(send().disabled).toBe(false);
  });

  it("shows the slide it is about when pressed", () => {
    show();
    fireEvent.click(screen.getByRole("button", { name: /Keep the closing\?.*Slide 3/ }));
    expect(useApp.getState()).toMatchObject({ selected: "outro", flashed: "outro" });
  });

  it.each([
    ["no slide", part({ questions: [{ ...part().questions[0]!, slide: null }] })],
    ["a slide that is gone", part({ questions: [{ ...part().questions[0]!, slide: "gone" }] })],
    ["a slide of another deck", part({ path: "other/deck.html" })],
  ])("is no link when it is about %s", (_, asked) => {
    show(asked);
    expect(screen.getByText("Keep the closing?")).toBeTruthy();
    expect(screen.queryByRole("button", { name: /Keep the closing/ })).toBeNull();
  });

  it("closed without an answer, takes none but still leads to its slide", () => {
    show(part({ status: "expired" }));
    expect(screen.getByText("Question closed")).toBeTruthy();
    expect(screen.queryByRole("radio")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: /Slide 3/ }));
    expect(useApp.getState().selected).toBe("outro");
  });

  it("says the agent waits for the answer", () => {
    show();
    expect(screen.getByTestId("reply-status").textContent).toContain("Waiting for your answer…");
  });
});
