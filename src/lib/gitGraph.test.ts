import { describe, expect, it } from "vitest";

import type { GraphRef } from "./api";
import {
  chipLabel,
  describeChip,
  type GraphGeometry,
  type GraphNode,
  graphPaths,
  laneCount,
  laneScale,
  layoutGraph,
  refChips,
} from "./gitGraph";

/** Commits from `hash:parent,parent` each. */
const commits = (...specs: string[]): GraphNode[] =>
  specs.map((spec) => {
    const [hash = "", parents = ""] = spec.split(":");
    return { hash, parents: parents.split(",").filter(Boolean) };
  });

/** A row as `lane/colour` and its lines as `from>to/colour`, with a `~` after a stub. */
const drawn = (...specs: string[]) =>
  layoutGraph(commits(...specs)).map((row) => [
    `${row.lane}/${row.color}`,
    ...row.lines.map((line) => `${line.from}>${line.to}/${line.color}${line.stub ? "~" : ""}`),
  ]);

describe("layoutGraph", () => {
  it("has nothing to lay out without commits", () => {
    expect(layoutGraph([])).toEqual([]);
    expect(laneCount([])).toBe(0);
  });

  it("keeps a line of commits in one lane and colour, ending at the root", () => {
    expect(drawn("c:b", "b:a", "a")).toEqual([["0/0", "0>0/0"], ["0/0", "0>0/0"], ["0/0"]]);
    expect(laneCount(layoutGraph(commits("c:b", "b:a", "a")))).toBe(1);
  });

  it("draws a root commit alone without a line", () => {
    expect(drawn("a")).toEqual([["0/0"]]);
  });

  it("curves a fork's second branch into the commit both come from", () => {
    // main: c - a, side: b - a
    expect(drawn("c:a", "b:a", "a")).toEqual([
      ["0/0", "0>0/0"],
      // The lane of c passes by b, and both end at a's dot.
      ["1/1", "0>0/0", "1>0/1"],
      ["0/0"],
    ]);
  });

  it("opens a lane for a merge's second parent and closes it where the branch began", () => {
    // m merges side (s) into main (b); both come from a.
    expect(drawn("m:b,s", "b:a", "s:a", "a")).toEqual([
      ["0/0", "0>0/0", "0>1/1"],
      ["0/0", "1>1/1", "0>0/0"],
      ["1/1", "0>0/0", "1>0/1"],
      ["0/0"],
    ]);
  });

  it("sends a merge's line to the lane already on its way to that parent", () => {
    // s is the tip of side and also merged into m: one lane goes to s, not two.
    const rows = drawn("t:s", "m:b,s", "b:a", "s:a", "a");
    expect(rows[0]).toEqual(["0/0", "0>0/0"]);
    // m is a tip of its own, in a new lane; its merge line goes to the lane of t, which waits for s.
    expect(rows[1]).toEqual(["1/1", "0>0/0", "1>1/1", "1>0/0"]);
    expect(rows[3]).toEqual(["0/0", "1>0/1", "0>0/0"]);
  });

  it("keeps two open branches in their own lanes and colours", () => {
    // x1-x2 and y1-y2 interleaved by date, never meeting within what was read.
    const rows = drawn("x2:x1", "y2:y1", "x1:x0", "y1:y0");
    expect(rows.map(([dot]) => dot)).toEqual(["0/0", "1/1", "0/0", "1/1"]);
    expect(rows[1]).toEqual(["1/1", "0>0/0", "1>1/1"]);
    // Where x ends in what was read, its line is a stub.
    expect(rows[2]).toEqual(["0/0", "1>1/1", "0>0/0~"]);
  });

  it("gives a lane that ended to the next branch, in a new colour", () => {
    // side (s) ends at its root; a later, unrelated tip (t) takes its lane.
    const rows = drawn("m:a", "s", "t:u", "a", "u");
    expect(rows.map(([dot]) => dot)).toEqual(["0/0", "1/1", "1/2", "0/0", "1/2"]);
    expect(laneCount(layoutGraph(commits("m:a", "s", "t:u", "a", "u")))).toBe(2);
  });

  it("fans an octopus merge out to a lane for each parent", () => {
    expect(drawn("m:a,b,c", "a:r", "b:r", "c:r", "r")).toEqual([
      ["0/0", "0>0/0", "0>1/1", "0>2/2"],
      ["0/0", "1>1/1", "2>2/2", "0>0/0"],
      ["1/1", "0>0/0", "2>2/2", "1>1/1"],
      // All three end at r's dot.
      ["2/2", "0>0/0", "1>0/1", "2>0/2"],
      ["0/0"],
    ]);
  });

  it("ends a line to a parent beyond what was read in a stub, without keeping a lane for it", () => {
    const rows = layoutGraph(commits("b:a", "a:older"));
    expect(rows[1]).toEqual({ lane: 0, color: 0, lines: [{ from: 0, to: 0, color: 0, stub: true }] });
    // A merge whose other parent was not read has a stub towards a lane of its own.
    expect(drawn("m:a,gone", "a")).toEqual([["0/0", "0>0/0", "0>1/1~"], ["0/0"]]);
    // Both parents beyond: two stubs, in two lanes.
    expect(drawn("m:gone,lost")).toEqual([["0/0", "0>0/0~", "0>1/1~"]]);
  });

  it("frees the lane of a branch whose beginning is beyond what was read for the next one", () => {
    // Twenty old branches, each one commit whose parent was not read, above a line of main.
    const tips = Array.from({ length: 20 }, (_, at) => `t${at}:old${at}`);
    const rows = layoutGraph(commits(...tips, "c:b", "b:a", "a"));
    expect(laneCount(rows)).toBe(1);
    expect(rows.at(-1)).toEqual({ lane: 0, color: 20, lines: [] });
    // While a branch that is still open keeps its lane beside them.
    const beside = layoutGraph(commits("c:b", ...tips, "b:a", "a"));
    expect(laneCount(beside)).toBe(2);
    expect(beside.slice(1, 21).every((row) => row.lane === 1)).toBe(true);
  });

  it("puts a row above the commit checked out when that is its only child", () => {
    // What the component does for uncommitted changes: a row whose parent is HEAD.
    expect(drawn("side:a", "uncommitted:head", "head:a", "a")).toEqual([
      ["0/0", "0>0/0"],
      ["1/1", "0>0/0", "1>1/1"],
      ["1/1", "0>0/0", "1>0/1"],
      ["0/0"],
    ]);
  });

  it("draws a parent named twice once", () => {
    expect(drawn("m:a,a", "a")).toEqual([["0/0", "0>0/0"], ["0/0"]]);
  });

  it("stays quick for a long history", () => {
    const many = Array.from({ length: 5000 }, (_, at) => ({ hash: `c${at}`, parents: [`c${at + 1}`] }));
    const rows = layoutGraph(many);
    expect(rows).toHaveLength(5000);
    expect(laneCount(rows)).toBe(1);
  });
});

const GEOMETRY: GraphGeometry = { rowHeight: 20, padding: 8, laneWidth: 12, maxWidth: 52, minLaneWidth: 3 };

describe("laneScale", () => {
  it("spaces the lanes evenly while they fit", () => {
    const { width, x } = laneScale(3, GEOMETRY);
    expect(width).toBe(40);
    expect([0, 1, 2].map(x)).toEqual([8, 20, 32]);
  });

  it("is as wide as one lane for one, and for none", () => {
    expect(laneScale(1, GEOMETRY).width).toBe(16);
    expect(laneScale(0, GEOMETRY).width).toBe(16);
  });

  it("squeezes more lanes than fit into the widest it gets", () => {
    const { width, x } = laneScale(10, GEOMETRY);
    expect(width).toBe(52);
    expect(x(0)).toBe(8);
    expect(x(9)).toBe(44);
    expect(x(1) - x(0)).toBe(4);
  });

  it("never brings the lanes closer than their least distance, and gets wider instead", () => {
    const { width, x } = laneScale(21, GEOMETRY);
    expect(x(1) - x(0)).toBe(3);
    expect(width).toBe(16 + 20 * 3);
    expect(x(20)).toBe(width - 8);
  });
});

describe("graphPaths", () => {
  it("draws straight lines down a lane and curves between lanes, one path per colour", () => {
    const rows = layoutGraph(commits("c:a", "b:a", "a"));
    const paths = graphPaths(rows, laneScale(2, GEOMETRY).x, 20, 3);
    expect(paths).toEqual(["M8 10V30M8 30V50", "M20 30C20 40 8 40 8 50", ""]);
  });

  it("draws a stub half as far, to the edge of its row", () => {
    const rows = layoutGraph(commits("m:gone,lost"));
    const paths = graphPaths(rows, laneScale(2, GEOMETRY).x, 20, 2);
    expect(paths).toEqual(["M8 10V20", "M8 10C8 15 20 15 20 20"]);
  });

  it("wraps the colours around the palette", () => {
    const rows = layoutGraph(commits("m:a,b,c", "a", "b", "c"));
    const paths = graphPaths(rows, laneScale(3, GEOMETRY).x, 20, 2);
    expect(paths).toHaveLength(2);
    // Colours 0 and 2 share the first path.
    expect(paths[0]).toContain("M8 10V30");
    expect(paths[0]).toContain("M8 10C8 20 32 20 32 30");
    expect(paths[1]).toContain("M8 10C8 20 20 20 20 30");
  });
});

describe("refChips", () => {
  const ref = (kind: GraphRef["kind"], name: string): GraphRef => ({ kind, name });
  const labels = (...refs: GraphRef[]) => refChips(refs).map((chip) => `${chip.kind} ${chipLabel(chip)}`);

  it("makes a chip of each name", () => {
    expect(labels(ref("head", "main"), ref("branch", "draft"), ref("remote", "origin/q3"), ref("tag", "v1"))).toEqual([
      "head main",
      "branch draft",
      "remote origin/q3",
      "tag v1",
    ]);
  });

  it("folds a remote branch into the local branch of its name at the same commit", () => {
    expect(labels(ref("head", "main"), ref("remote", "origin/main"), ref("remote", "fork/main"))).toEqual([
      "head main | origin | fork",
    ]);
    expect(labels(ref("branch", "talks/q3"), ref("remote", "origin/talks/q3"), ref("remote", "origin/q3"))).toEqual([
      "branch talks/q3 | origin",
      "remote origin/q3",
    ]);
  });

  it("leaves a commit checked out on no branch, and tags, as they are", () => {
    expect(labels(ref("head", "HEAD"), ref("remote", "origin/HEAD-ish"), ref("tag", "main"))).toEqual([
      "head HEAD",
      "remote origin/HEAD-ish",
      "tag main",
    ]);
    expect(refChips([])).toEqual([]);
  });

  it("says in words what kind of name a chip is", () => {
    const said = (...refs: GraphRef[]) => refChips(refs).map(describeChip);
    expect(said(ref("head", "main"), ref("remote", "origin/main"), ref("remote", "fork/main"))).toEqual([
      "Current branch main, also on origin, fork",
    ]);
    expect(said(ref("branch", "draft"), ref("remote", "origin/q3"), ref("tag", "v1.0"))).toEqual([
      "Branch draft",
      "Remote branch origin/q3",
      "Tag v1.0",
    ]);
    expect(said(ref("head", "HEAD"))).toEqual(["Checked out, on no branch: HEAD"]);
  });
});
