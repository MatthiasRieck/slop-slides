// @vitest-environment node
import { describe, expect, it } from "vitest";

import { answerOf, NO_ANSWER, pickOption, type Question, writeAnswer } from "./questions";

const question = (multiSelect: boolean): Question => ({
  question: "Which?",
  slide: null,
  options: [
    { label: "Red", description: null },
    { label: "Blue", description: null },
  ],
  multiSelect,
});

describe("answering a question", () => {
  it("has one answer: the option picked last, or what is written", () => {
    const one = question(false);
    let draft = pickOption(one, NO_ANSWER, "Red");
    draft = pickOption(one, draft, "Blue");
    expect(answerOf(one, draft)).toEqual(["Blue"]);
    draft = writeAnswer(one, draft, " Green ");
    expect(answerOf(one, draft)).toEqual(["Green"]);
    expect(answerOf(one, pickOption(one, draft, "Red"))).toEqual(["Red"]);
  });

  it("keeps the pick when nothing is written", () => {
    const one = question(false);
    expect(answerOf(one, writeAnswer(one, pickOption(one, NO_ANSWER, "Red"), "  "))).toEqual(["Red"]);
  });

  it("takes several answers, in the options' order, and what is written", () => {
    const many = question(true);
    let draft = pickOption(many, NO_ANSWER, "Blue");
    draft = pickOption(many, draft, "Red");
    draft = writeAnswer(many, draft, "Green");
    expect(answerOf(many, draft)).toEqual(["Red", "Blue", "Green"]);
    expect(answerOf(many, pickOption(many, draft, "Blue"))).toEqual(["Red", "Green"]);
  });

  it("is none until something is picked or written", () => {
    expect(answerOf(question(false), NO_ANSWER)).toEqual([]);
  });
});
