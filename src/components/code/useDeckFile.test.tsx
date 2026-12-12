import { renderHook, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { Deck } from "../../lib/api";
import { DECK_HTML, deckFor } from "../../test/fixtures";
import { useDeckFile } from "./useDeckFile";

let disk = DECK_HTML;
const fetchMock = vi.fn(async () => new Response(disk, { status: 200 }));

beforeEach(() => {
  disk = DECK_HTML;
  fetchMock.mockClear();
  vi.stubGlobal("fetch", fetchMock);
});
afterEach(() => vi.unstubAllGlobals());

describe("useDeckFile", () => {
  it("reads the file again when only the deck's instructions for the agent changed", async () => {
    const deck: Deck = deckFor(DECK_HTML);
    const { result, rerender } = renderHook(({ deck }) => useDeckFile(deck, true), { initialProps: { deck } });
    await waitFor(() => expect(result.current.source).toBe(DECK_HTML));
    expect(fetchMock).toHaveBeenCalledOnce();

    // The same deck again, as after a save that changed nothing: not read twice.
    rerender({ deck: { ...deck } });
    expect(fetchMock).toHaveBeenCalledOnce();

    // The instructions are no part of the shell or slide hashes, but they are in the file.
    disk = DECK_HTML.replace("</title>", '</title><meta name="slopslide-instructions" content="Be brief.">');
    rerender({ deck: { ...deck, instructions: "Be brief.", instructionsRev: "a1" } });
    await waitFor(() => expect(result.current.source).toBe(disk));
    expect(fetchMock).toHaveBeenCalledTimes(2);
  });
});
