// The commit graph's drawing, worked out from the commits alone: which lane each commit's dot is
// in, the lines from each row to the next, and the names shown before a commit's subject.
import type { GraphRef } from "./api";

/** A commit as the layout needs it. Commits come newest first, each before its parents. */
export interface GraphNode {
  hash: string;
  /** The first parent first. A parent that is not among the commits is beyond what was read. */
  parents: string[];
}

/** A line from the middle of one row, in lane `from`, to the middle of the next, in lane `to`. */
export interface GraphLine {
  from: number;
  to: number;
  /** The colour of the branch it belongs to, counted up from 0; the drawing wraps it around its palette. */
  color: number;
}

export interface GraphRow {
  /** The lane of the commit's dot, 0 being the leftmost. */
  lane: number;
  color: number;
  /** The lines between this row and the next: of this commit to its parents, and of the lanes passing by. */
  lines: GraphLine[];
}

/** A lane on its way down to the commit `hash`. */
interface Lane {
  hash: string;
  color: number;
}

/** A lane as it leaves a row: `from` is where it is in that row, `lane` where it runs on. */
interface Link extends Lane {
  from: number;
  lane: number;
}

function firstFree(lanes: (Lane | null)[]): number {
  const free = lanes.indexOf(null);
  return free < 0 ? lanes.length : free;
}

/**
 * Lays the commits out in lanes. A commit sits in the lane that waits for it, the leftmost when
 * several children do (the others curve into it there, and their lanes are free again), or in a
 * new lane with a new colour when nothing waits for it (the tip of a branch). Its first parent
 * goes on in its lane and colour. Each other parent (a merge) is reached by a line to the lane
 * already on its way there, or to a new lane. A lane whose commit is beyond what was read runs
 * on past the last row.
 */
export function layoutGraph(commits: GraphNode[]): GraphRow[] {
  const lanes: (Lane | null)[] = [];
  let colors = 0;
  const placed = commits.map((commit) => {
    const waiting = lanes.flatMap((lane, at) => (lane?.hash === commit.hash ? [at] : []));
    const lane = waiting[0] ?? firstFree(lanes);
    const color = lanes[lane]?.color ?? colors++;
    for (const at of waiting) lanes[at] = null;
    // The lanes passing by this row.
    const links: Link[] = lanes.flatMap((other, at) => (other ? [{ ...other, from: at, lane: at }] : []));
    const [first, ...merged] = [...new Set(commit.parents)];
    if (first !== undefined) {
      lanes[lane] = { hash: first, color };
      links.push({ hash: first, color, from: lane, lane });
    }
    for (const parent of merged) {
      let to = lanes.findIndex((other) => other?.hash === parent);
      if (to < 0) {
        to = firstFree(lanes);
        lanes[to] = { hash: parent, color: colors++ };
      }
      links.push({ ...lanes[to]!, from: lane, lane: to });
    }
    // A lane that ended at the right edge leaves no gap behind.
    while (lanes.length > 0 && lanes[lanes.length - 1] === null) lanes.pop();
    return { lane, color, links };
  });
  return placed.map(({ lane, color, links }, row) => {
    const next = commits[row + 1];
    const nextLane = placed[row + 1]?.lane;
    const lines = links.map((link) => ({
      from: link.from,
      // Every lane that waits for the next commit ends at its dot.
      to: next && nextLane !== undefined && link.hash === next.hash ? nextLane : link.lane,
      color: link.color,
    }));
    return { lane, color, lines };
  });
}

/** How many lanes the drawing takes: the rightmost one any dot or line is in, plus one. */
export function laneCount(rows: GraphRow[]): number {
  let most = -1;
  for (const row of rows) {
    most = Math.max(most, row.lane);
    for (const line of row.lines) most = Math.max(most, line.from, line.to);
  }
  return most + 1;
}

/** Where the lanes are drawn. */
export interface GraphGeometry {
  rowHeight: number;
  /** From the drawing's edge to the middle of the first lane, and from the last lane to the other edge. */
  padding: number;
  /** From the middle of one lane to the next. */
  laneWidth: number;
  /** How wide the drawing gets at most: with more lanes than fit, the lanes move closer together. */
  maxWidth: number;
}

/** The drawing's width and the horizontal middle of each lane, for `lanes` lanes. */
export function laneScale(lanes: number, geometry: GraphGeometry): { width: number; x: (lane: number) => number } {
  const { padding, laneWidth, maxWidth } = geometry;
  const gaps = Math.max(0, lanes - 1);
  const step = gaps === 0 ? 0 : Math.min(laneWidth, (maxWidth - 2 * padding) / gaps);
  return { width: 2 * padding + gaps * step, x: (lane) => padding + lane * step };
}

/** A number as short as an SVG path takes it. */
const short = (value: number) => String(Math.round(value * 100) / 100);

/**
 * The lines of the whole graph as SVG path data, one path per colour of a palette of `palette`
 * colours (a line's colour wraps around it): straight down a lane, and an S-curve from one lane
 * to another. Few paths, however many commits.
 */
export function graphPaths(rows: GraphRow[], x: (lane: number) => number, rowHeight: number, palette: number) {
  const paths: string[] = Array.from({ length: palette }, () => "");
  rows.forEach((row, at) => {
    const top = at * rowHeight + rowHeight / 2;
    const bottom = top + rowHeight;
    const middle = top + rowHeight / 2;
    for (const line of row.lines) {
      const from = short(x(line.from));
      const to = short(x(line.to));
      const curve =
        line.from === line.to
          ? `M${from} ${short(top)}V${short(bottom)}`
          : `M${from} ${short(top)}C${from} ${short(middle)} ${to} ${short(middle)} ${to} ${short(bottom)}`;
      paths[line.color % palette] += curve;
    }
  });
  return paths;
}

/** A name shown before a commit's subject. */
export interface RefChip {
  kind: GraphRef["kind"];
  name: string;
  /** The remotes whose branch of the same name is at this commit too: `main | origin`. */
  remotes: string[];
}

/** The remote of a remote branch (`origin` of `origin/talks/q3`) and the branch's name there. */
function splitRemote(name: string): [string, string] {
  const slash = name.indexOf("/");
  return slash < 0 ? [name, ""] : [name.slice(0, slash), name.slice(slash + 1)];
}

/**
 * The chips of a commit's names, in their order: a remote branch at the same commit as the local
 * branch of its name is not a chip of its own, the local branch's chip names its remote.
 */
export function refChips(refs: GraphRef[]): RefChip[] {
  const local = new Set(refs.filter((ref) => ref.kind === "head" || ref.kind === "branch").map((ref) => ref.name));
  const remotes = refs.filter((ref) => ref.kind === "remote").map((ref) => splitRemote(ref.name));
  return refs
    .filter((ref) => ref.kind !== "remote" || !local.has(splitRemote(ref.name)[1]))
    .map((ref) => ({
      kind: ref.kind,
      name: ref.name,
      remotes:
        ref.kind === "head" || ref.kind === "branch"
          ? remotes.filter(([, branch]) => branch === ref.name).map(([remote]) => remote)
          : [],
    }));
}

/** What a chip says. */
export const chipLabel = (chip: RefChip) => [chip.name, ...chip.remotes].join(" | ");
