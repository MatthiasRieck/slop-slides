import type { Branch, DeckChanges } from "../../lib/api";

type Where = Pick<DeckChanges, "branch" | "detached">;

/** What typing `text` as a branch's name gives: git takes no spaces in one, so they become dashes. */
export function typedBranchName(text: string): string {
  return text.trimStart().replace(/\s+/g, "-");
}

/** Why a branch named `name` cannot be made yet; null when it can be tried. Git has the last word on a name. */
export function newBranchWaitsFor(name: string, branches: Branch[] | null): string | null {
  if (name === "") return "Name the branch first";
  if (branches?.some((branch) => branch.name === name)) return `A branch named ${name} already exists`;
  return null;
}

/** What the branch button says about where the next commit goes. */
export function branchTitle({ branch, detached }: Where): string {
  if (detached) return "A commit is checked out, not a branch: a commit made now is on no branch";
  return `On branch ${branch}: commits go here. Switch or make a branch`;
}

/** What the commit button does, and to which branch: `all` when it stages everything first. */
export function commitTitle(all: boolean, { branch, detached }: Where): string {
  const what = all ? "Stage everything in this deck and its folder, and commit it" : "Commit what is staged";
  if (detached) return `${what}, on no branch`;
  return branch ? `${what} to ${branch}` : what;
}
