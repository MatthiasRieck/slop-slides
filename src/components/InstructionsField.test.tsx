import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { MAX_INSTRUCTIONS } from "../lib/instructions";
import { INSTRUCTIONS_SAVE_DELAY, InstructionsField } from "./InstructionsField";

const onSave = vi.fn(async (_text: string) => true);

beforeEach(() => {
  vi.useFakeTimers();
  onSave.mockReset().mockResolvedValue(true);
});
afterEach(() => vi.useRealTimers());

const field = () => screen.getByRole("textbox") as HTMLTextAreaElement;
const type = (text: string) => fireEvent.change(field(), { target: { value: text } });
/** Lets the pause before a save pass, and the save answer. */
const pause = () => act(() => vi.advanceTimersByTimeAsync(INSTRUCTIONS_SAVE_DELAY));
const status = () => screen.queryByRole("status")?.textContent ?? null;

function show(saved = "") {
  return render(<InstructionsField id="f" saved={saved} onSave={onSave} placeholder="e.g. Be brief." />);
}

describe("InstructionsField", () => {
  it("shows the instructions as kept, or what to write where there are none", () => {
    const view = show();
    expect(field().value).toBe("");
    expect(field().placeholder).toBe("e.g. Be brief.");
    expect(status()).toBeNull();
    view.unmount();
    show("Be brief.\nNo emoji.");
    expect(field().value).toBe("Be brief.\nNo emoji.");
  });

  it("saves once typing pauses, tidied, and says so", async () => {
    show();
    type("Be");
    type(" Be brief.\n\n- No emoji\n");
    expect(status()).toBe("Saving…");
    expect(onSave).not.toHaveBeenCalled();
    await pause();
    expect(onSave).toHaveBeenCalledTimes(1);
    expect(onSave).toHaveBeenCalledWith("Be brief.\n\n- No emoji");
    expect(status()).toBe("Saved");
    // What was typed stays as typed: the field is not rewritten under the cursor.
    expect(field().value).toBe(" Be brief.\n\n- No emoji\n");
  });

  it("saves on leaving the field, without waiting", async () => {
    show("Old.");
    type("New.");
    await act(async () => fireEvent.blur(field()));
    expect(onSave).toHaveBeenCalledWith("New.");
    await pause();
    expect(onSave).toHaveBeenCalledTimes(1);
  });

  it("saves what is still typed when it goes away", async () => {
    const view = show("Old.");
    type("Newer.");
    view.unmount();
    await act(async () => {});
    expect(onSave).toHaveBeenCalledWith("Newer.");
  });

  it("saves nothing that is as kept already: only blank around it changed", async () => {
    show("Be brief.");
    type("Be brief. \n");
    await pause();
    expect(onSave).not.toHaveBeenCalled();
    expect(status()).toBe("Saved");
  });

  it("clears the instructions when the text is taken out", async () => {
    show("Be brief.");
    type("  ");
    await pause();
    expect(onSave).toHaveBeenCalledWith("");
  });

  it("saves one after the other, so the last text typed is the one kept", async () => {
    let finish: (kept: boolean) => void = () => {};
    onSave.mockImplementationOnce(() => new Promise<boolean>((resolve) => (finish = resolve)));
    show();
    type("One");
    await pause();
    type("One, two");
    await pause();
    expect(onSave).toHaveBeenCalledTimes(1);
    expect(status()).toBe("Saving…");
    await act(async () => finish(true));
    expect(onSave.mock.calls.map(([text]) => text)).toEqual(["One", "One, two"]);
    expect(status()).toBe("Saved");
  });

  it("says when they were not saved, keeping what was typed", async () => {
    onSave.mockResolvedValueOnce(false);
    show("Old.");
    type("New.");
    await pause();
    expect(status()).toBe("Not saved");
    expect(field().value).toBe("New.");
    onSave.mockRejectedValueOnce(new Error("gone"));
    type("Newer.");
    await pause();
    expect(status()).toBe("Not saved");
  });

  it("tries again on leaving the field what could not be saved", async () => {
    onSave.mockResolvedValueOnce(false);
    show("Old.");
    type("New.");
    await pause();
    expect(status()).toBe("Not saved");
    await act(async () => fireEvent.blur(field()));
    expect(onSave.mock.calls.map(([text]) => text)).toEqual(["New.", "New."]);
    expect(status()).toBe("Saved");
    // Kept now: leaving again saves nothing.
    await act(async () => fireEvent.blur(field()));
    expect(onSave).toHaveBeenCalledTimes(2);
  });

  it("keeps text that could not be saved when the instructions change elsewhere, and saves it as it goes away", async () => {
    onSave.mockResolvedValueOnce(false);
    const view = show("Old.");
    type("Mine.");
    await pause();
    view.rerender(<InstructionsField id="f" saved="From elsewhere." onSave={onSave} placeholder="" />);
    expect(field().value).toBe("Mine.");
    view.unmount();
    await act(async () => {});
    expect(onSave.mock.calls.map(([text]) => text)).toEqual(["Mine.", "Mine."]);
  });

  it("takes back text whose save was still on its way when the field went away", async () => {
    let finish: (kept: boolean) => void = () => {};
    onSave.mockImplementationOnce(() => new Promise<boolean>((resolve) => (finish = resolve)));
    const view = show("");
    type("One");
    await pause();
    // Taken out again, and the field left, before the first save answered.
    type("");
    view.unmount();
    await act(async () => finish(true));
    expect(onSave.mock.calls.map(([text]) => text)).toEqual(["One", ""]);
  });

  it("follows a change from elsewhere, but not while the user types", async () => {
    const view = show("Old.");
    const again = (saved: string) =>
      view.rerender(<InstructionsField id="f" saved={saved} onSave={onSave} placeholder="" />);
    again("From another window.");
    expect(field().value).toBe("From another window.");
    type("Mine");
    again("From the agent.");
    expect(field().value).toBe("Mine");
    await pause();
    expect(onSave).toHaveBeenCalledWith("Mine");
    // Saved: what comes back for it leaves the typed text, and a later change shows again.
    again("Mine");
    expect(field().value).toBe("Mine");
    again("Undone.");
    expect(field().value).toBe("Undone.");
    expect(status()).toBeNull();
  });

  it("does not save text that is too long, and says by how much it is", async () => {
    show();
    type("x".repeat(MAX_INSTRUCTIONS - 10));
    expect(screen.getByText("10 characters left")).toBeTruthy();
    await pause();
    expect(onSave).toHaveBeenCalledTimes(1);
    type("x".repeat(MAX_INSTRUCTIONS + 1234));
    expect(status()).toBe("1,234 characters too long: not saved");
    expect(field().getAttribute("aria-invalid")).toBe("true");
    await pause();
    await act(async () => fireEvent.blur(field()));
    expect(onSave).toHaveBeenCalledTimes(1);
    // Short enough again: saved after all.
    type("x".repeat(MAX_INSTRUCTIONS));
    expect(field().getAttribute("aria-invalid")).toBeNull();
    await pause();
    expect(onSave).toHaveBeenCalledTimes(2);
    expect(status()).toBe("Saved");
  });

  it("is described by what its place says about it", () => {
    render(<InstructionsField id="f" saved="" onSave={onSave} placeholder="" describedBy="about" />);
    expect(field().getAttribute("aria-describedby")).toBe("about");
    expect(field().id).toBe("f");
  });
});
