import { describe, expect, it } from "vitest";

import { branchTitle, commitTitle, newBranchWaitsFor, typedBranchName } from "./branches";

describe("a branch's name as typed", () => {
  it.each([
    ["talks q3", "talks-q3"],
    ["my new  branch", "my-new-branch"],
    ["  draft", "draft"],
    ["draft ", "draft-"],
    ["talks/q3", "talks/q3"],
    ["a\tb", "a-b"],
    ["", ""],
  ])("%j becomes %j", (typed, name) => {
    expect(typedBranchName(typed)).toBe(name);
  });
});

describe("what a new branch waits for", () => {
  const branches = [
    { name: "main", current: true },
    { name: "draft", current: false },
  ];

  it("is a name, and one that is not taken", () => {
    expect(newBranchWaitsFor("", branches)).toBe("Name the branch first");
    expect(newBranchWaitsFor("draft", branches)).toBe("A branch named draft already exists");
    expect(newBranchWaitsFor("draft-2", branches)).toBeNull();
  });

  it("leaves a name to git while the branches are not read", () => {
    expect(newBranchWaitsFor("draft", null)).toBeNull();
  });
});

describe("where commits go", () => {
  it("is the branch checked out, or none", () => {
    expect(branchTitle({ branch: "main", detached: false })).toContain("On branch main: commits go here");
    expect(branchTitle({ branch: null, detached: true })).toContain("on no branch");
  });

  it("is in what the commit button says", () => {
    expect(commitTitle(false, { branch: "talks/q3", detached: false })).toBe("Commit what is staged to talks/q3");
    expect(commitTitle(true, { branch: "talks/q3", detached: false })).toBe(
      "Stage everything in this deck and its folder, and commit it to talks/q3",
    );
    expect(commitTitle(false, { branch: null, detached: true })).toBe("Commit what is staged, on no branch");
    expect(commitTitle(false, { branch: null, detached: false })).toBe("Commit what is staged");
  });
});
