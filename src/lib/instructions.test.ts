import { describe, expect, it } from "vitest";

import { instructionsLength, MAX_INSTRUCTIONS, tidyInstructions } from "./instructions";

describe("instructions", () => {
  it("are kept with plain line ends and nothing around them", () => {
    expect(tidyInstructions("  Be brief.\r\n\r\n- No emoji\r  \n")).toBe("Be brief.\n\n- No emoji");
    expect(tidyInstructions(" \n\t")).toBe("");
    // What is inside the text stays: indentation, blank lines, spaces at line ends.
    expect(tidyInstructions("a  \n\n\n  b")).toBe("a  \n\n\n  b");
  });

  it("are counted in characters, as the backend counts them", () => {
    expect(instructionsLength(" héllo\r\n ")).toBe(5);
    expect(instructionsLength("🙂🙂")).toBe(2);
    expect(instructionsLength("x".repeat(MAX_INSTRUCTIONS))).toBe(20_000);
  });
});
