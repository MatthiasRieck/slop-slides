import { GitGraph as GitGraphIcon, RefreshCw, Tag } from "lucide-react";
import { type CSSProperties, memo, type ReactNode, useEffect, useMemo } from "react";

import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Empty, EmptyContent, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from "@/components/ui/empty";
import { Spinner } from "@/components/ui/spinner";
import { useChanges } from "../../changesStore";
import { useGraph } from "../../graphStore";
import type { CommitGraph, DeckChanges, GraphCommit } from "../../lib/api";
import {
  chipLabel,
  describeChip,
  type GraphGeometry,
  type GraphRow,
  graphPaths,
  laneCount,
  laneScale,
  layoutGraph,
  type RefChip,
  refChips,
} from "../../lib/gitGraph";
import { cn, plural, relativeTime } from "../../lib/utils";
import { lintKey, reportingErrors, showSuccess, useApp } from "../../store";

/**
 * Rows are all this high, so the drawing beside them lines up with them. With more lanes than
 * fit, they move closer, but no closer than a dot is wide: beyond that the drawing gets wider
 * and the list scrolls sideways.
 */
const GEOMETRY: GraphGeometry = { rowHeight: 28, padding: 10, laneWidth: 14, maxWidth: 90, minLaneWidth: 8 };

/** The room a row's text keeps beside the drawing, however wide that gets. */
const TEXT_WIDTH = 180;

/** The colours of the branches, from the theme, so they read in light and dark; they repeat after the last. */
const LANE_COLORS = ["var(--primary)", "var(--success)", "var(--warning)", "var(--info)", "var(--destructive)"];
const laneColor = (color: number) => LANE_COLORS[color % LANE_COLORS.length]!;

/** The row above the commit checked out, for what is not committed; no commit has this for a hash. */
const UNCOMMITTED = "uncommitted";

/**
 * The sidebar's Graph tab: the commits of the deck's repository, newest first, as the Git Graph
 * of an editor shows them. A coloured lane per branch with a dot per commit (a ring for the one
 * checked out), the names that point at a commit before its subject, then when, by whom and its
 * hash, which a click copies. Looking is all a click on a row does; another local branch's name
 * offers to switch to it.
 */
export function GitGraph() {
  const deck = useApp((s) => s.deck?.id ?? null);
  const inRepository = useChanges((s) => deck !== null && s.repository === deck);
  // Whether the deck is in a repository is asked when it opens (see ModeTabs): until git
  // answered, nothing is known, and saying that it is in none would be wrong for most decks.
  const checked = useChanges((s) => deck !== null && s.repositoryChecked === deck);
  if (!deck) return <Message title="No deck open">The commit graph is of the repository an open deck is in.</Message>;
  if (!inRepository && !checked) return <Reading />;
  if (!inRepository) {
    return <Message title="No repository">This deck is not in a git repository, so it has no commits to show.</Message>;
  }
  return <Graph deck={deck} />;
}

function Reading() {
  return (
    <Empty role="status" className="h-full rounded-none">
      <EmptyHeader>
        <EmptyMedia variant="icon">
          <Spinner aria-hidden="true" />
        </EmptyMedia>
        <EmptyDescription className="text-xs/relaxed">Reading commits…</EmptyDescription>
      </EmptyHeader>
    </Empty>
  );
}

/**
 * What Git mode last found that the graph shows too: the commit and branch checked out (another
 * after a commit, a new branch or a switch), and what is left to commit, which is what the row
 * of uncommitted changes stands for (gone after discarding the last changed file, say).
 */
function tipOf(changes: DeckChanges | null): string {
  if (!changes) return "";
  const { commit, branch, stagedFiles, hasUnstaged, files } = changes;
  return [commit?.hash, branch, stagedFiles, hasUnstaged, files.length].join("|");
}

/**
 * Reads the commits when the deck or the repository changes, when a turn of the agent starts or
 * ends (it may have committed or switched branch, which changes nothing in the deck), and on
 * coming back to the window.
 */
function useRefreshGraph(deck: string) {
  // The deck's key is worked out once per deck object, not on every update of the store.
  const content = useApp((s) => `${s.assetsRev}|${lintKey(s.deck)}`);
  const running = useApp((s) => s.running);
  const tip = useChanges((s) => (s.deck === deck ? tipOf(s.changes) : ""));
  // biome-ignore lint/correctness/useExhaustiveDependencies: read again whenever the deck's content, the agent's turn or what Git mode found changes
  useEffect(() => {
    void useGraph.getState().refresh(deck);
  }, [deck, content, running, tip]);
  useEffect(() => {
    const onFocus = () => void useGraph.getState().refresh(deck);
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, [deck]);
}

function Graph({ deck }: { deck: string }) {
  const graph = useGraph((s) => (s.deck === deck ? s.graph : null));
  const error = useGraph((s) => (s.deck === deck ? s.error : null));
  useRefreshGraph(deck);

  if (error) {
    return (
      <Message title="Could not read the commits" role="alert">
        <span className="selectable whitespace-pre-wrap break-words">{error}</span>
        <EmptyContent className="mt-3">
          <Button variant="outline" size="xs" onClick={() => void useGraph.getState().refresh(deck)}>
            <RefreshCw data-icon="inline-start" />
            Retry
          </Button>
        </EmptyContent>
      </Message>
    );
  }
  if (!graph) return <Reading />;
  if (graph.commits.length === 0 && !graph.uncommitted) {
    return <Message title="No commits yet">The first commit of this repository will show here.</Message>;
  }
  return <Commits deck={deck} graph={graph} />;
}

function Message({ title, role, children }: { title: string; role?: "alert"; children: ReactNode }) {
  return (
    <Empty role={role} className="h-full rounded-none">
      <EmptyHeader>
        <EmptyMedia variant="icon">
          <GitGraphIcon />
        </EmptyMedia>
        <EmptyTitle>{title}</EmptyTitle>
        <EmptyDescription className="text-xs/relaxed">{children}</EmptyDescription>
      </EmptyHeader>
    </Empty>
  );
}

/** The rows the graph draws: the commits, under a row for what is not committed, if anything. */
function nodesOf({ commits, uncommitted }: CommitGraph) {
  if (!uncommitted) return commits;
  // Attached to the commit checked out, when that is among those read.
  const head = commits.find((commit) => commit.head);
  return [{ hash: UNCOMMITTED, parents: head ? [head.hash] : [] }, ...commits];
}

/** The list: the lanes drawn once behind all rows, and a row of text per commit beside them. */
function Commits({ deck, graph }: { deck: string; graph: CommitGraph }) {
  const { rows, width, x, paths } = useMemo(() => {
    const rows = layoutGraph(nodesOf(graph));
    const scale = laneScale(laneCount(rows), GEOMETRY);
    return { rows, ...scale, paths: graphPaths(rows, scale.x, GEOMETRY.rowHeight, LANE_COLORS.length) };
  }, [graph]);
  const offset = graph.uncommitted ? 1 : 0;
  const head = graph.commits.findIndex((commit) => commit.head);
  const checkedOut = graph.commits[head];
  return (
    <div className="@container h-full overflow-auto" data-testid="git-graph">
      {/* A drawing of many lanes leaves the text its room, and the list scrolls sideways. */}
      <ol aria-label="Commits" className="relative py-1 text-xs" style={{ minWidth: width + TEXT_WIDTH }}>
        <Lanes
          rows={rows}
          headRow={head < 0 ? -1 : head + offset}
          uncommitted={graph.uncommitted}
          width={width}
          x={x}
          paths={paths}
        />
        {graph.uncommitted && (
          <li
            data-row="uncommitted"
            className="flex items-center pr-2 text-muted-foreground italic"
            style={rowStyle(width)}
          >
            <span className="truncate">Uncommitted changes</span>
            {checkedOut && <span className="sr-only">, on top of {checkedOut.subject}</span>}
          </li>
        )}
        {graph.commits.map((commit, at) => (
          <CommitRow key={commit.hash} deck={deck} commit={commit} color={rows[at + offset]!.color} indent={width} />
        ))}
      </ol>
      {graph.hasMore && (
        <p className="px-3 pt-1 pb-3 text-2xs text-muted-foreground">
          The newest {plural(graph.commits.length, "commit")}; the repository has more.
        </p>
      )}
    </div>
  );
}

const rowStyle = (indent: number): CSSProperties => ({ height: GEOMETRY.rowHeight, paddingLeft: indent });

/**
 * The drawing: every line of a colour in one path, and a dot per row in its lane. The commit
 * checked out is a ring, what is not committed a dashed one.
 */
function Lanes(props: {
  rows: GraphRow[];
  /** The row of the commit checked out; -1 when it is not among the rows. */
  headRow: number;
  /** The first row is for what is not committed. */
  uncommitted: boolean;
  width: number;
  x: (lane: number) => number;
  paths: string[];
}) {
  const { rows, headRow, uncommitted, width, x, paths } = props;
  const { rowHeight } = GEOMETRY;
  return (
    <svg
      aria-hidden="true"
      data-testid="lanes"
      width={width}
      height={rows.length * rowHeight}
      fill="none"
      // Under the list's top padding, as the rows are.
      className="pointer-events-none absolute top-1 left-0"
    >
      {paths.map(
        (d, color) => d && <path key={LANE_COLORS[color]} d={d} stroke={laneColor(color)} strokeWidth={1.5} />,
      )}
      {rows.map((row, at) => {
        const kind = uncommitted && at === 0 ? "uncommitted" : at === headRow ? "head" : "commit";
        const stroke = laneColor(row.color);
        const center = { cx: x(row.lane), cy: at * rowHeight + rowHeight / 2 };
        return kind === "commit" ? (
          // biome-ignore lint/suspicious/noArrayIndexKey: the rows are drawn anew, in order, with each graph
          <circle key={at} data-dot={kind} {...center} r={3.5} fill={stroke} />
        ) : (
          <circle
            // biome-ignore lint/suspicious/noArrayIndexKey: the rows are drawn anew, in order, with each graph
            key={at}
            data-dot={kind}
            {...center}
            r={4}
            fill="var(--background)"
            stroke={stroke}
            strokeWidth={2}
            strokeDasharray={kind === "uncommitted" ? "2.5 1.5" : undefined}
          />
        );
      })}
    </svg>
  );
}

/** When, by whom and which commit, in full: what a narrow sidebar has no room for, on hovering the row. */
const rowTitle = (commit: GraphCommit) =>
  `${commit.subject}\n${commit.author}, ${new Date(commit.date * 1000).toLocaleString()}\n${commit.hash}`;

/**
 * A commit: its names, its subject (muted for a merge, bold for the commit checked out), and, as
 * far as the sidebar's width goes, its hash, its date and its author.
 */
const CommitRow = memo(function CommitRow(props: { deck: string; commit: GraphCommit; color: number; indent: number }) {
  const { deck, commit, color, indent } = props;
  const chips = refChips(commit.refs);
  const merge = commit.parents.length > 1;
  const copy = () =>
    void reportingErrors(async () => {
      await navigator.clipboard.writeText(commit.hash);
      showSuccess(`Copied ${commit.shortHash}`);
    }, "Could not copy the hash: ");
  return (
    <li
      data-row={commit.head ? "head" : merge ? "merge" : "commit"}
      // The commit checked out, which the drawing shows as a ring and the row in bold.
      aria-current={commit.head ? "true" : undefined}
      title={rowTitle(commit)}
      className="flex items-center gap-2 pr-2 hover:bg-muted/60"
      style={rowStyle(indent)}
    >
      {chips.length > 0 && (
        <span className="flex max-w-[45%] min-w-0 shrink-0 items-center gap-1 overflow-hidden">
          {chips.map((chip) => (
            <Chip key={`${chip.kind} ${chip.name}`} deck={deck} chip={chip} color={laneColor(color)} />
          ))}
        </span>
      )}
      <span
        data-testid="subject"
        className={cn("min-w-0 flex-1 truncate", merge && "text-muted-foreground", commit.head && "font-semibold")}
      >
        {commit.subject}
      </span>
      {/* When and by whom are columns only where there is room; a screen reader gets them either way. */}
      <span className="sr-only">
        {commit.head && "checked out, "}
        {merge && "a merge, "}
        {relativeTime(commit.date * 1000)}, by {commit.author}
      </span>
      <span aria-hidden="true" className="hidden w-16 shrink-0 truncate text-muted-foreground @md:block">
        {relativeTime(commit.date * 1000)}
      </span>
      <span aria-hidden="true" className="hidden w-24 shrink-0 truncate text-muted-foreground @lg:block">
        {commit.author}
      </span>
      <Button
        variant="ghost"
        size="2xs"
        tooltip="Copy the commit's hash"
        tooltipSide="left"
        onClick={copy}
        className="hidden shrink-0 px-1 font-mono font-normal text-muted-foreground @xs:inline-flex"
      >
        {commit.shortHash}
      </Button>
    </li>
  );
});

const CHIP =
  "inline-flex h-4.5 max-w-28 min-w-0 shrink-0 items-center gap-0.5 rounded border px-1 text-2xs font-medium";

/**
 * A name at a commit, in its lane's colour: filled for what is checked out, outlined otherwise,
 * a tag with its mark. Another local branch's is a button that offers to switch to it.
 */
function Chip({ deck, chip, color }: { deck: string; chip: RefChip; color: string }) {
  const label = chipLabel(chip);
  const style: CSSProperties =
    chip.kind === "head"
      ? { borderColor: color, backgroundColor: color, color: "var(--background)" }
      : { borderColor: color, color, backgroundColor: `color-mix(in oklab, ${color} 10%, transparent)` };
  const content = (
    <>
      {chip.kind === "tag" && <Tag aria-hidden="true" className="size-2.5 shrink-0" />}
      <span data-label className="truncate">
        {label}
      </span>
    </>
  );
  if (chip.kind !== "branch") {
    return (
      <span data-ref={chip.kind} className={CHIP} style={style}>
        {/* Its kind is in its looks alone; in words for a screen reader. */}
        <span className="sr-only">{describeChip(chip)}</span>
        <span aria-hidden="true" className="contents">
          {content}
        </span>
      </span>
    );
  }
  const switchTo = async () => {
    await useChanges.getState().switchBranch(deck, chip.name);
    // Not for a deck closed meanwhile: the store reads the commits of the open deck only.
    await useGraph.getState().refresh(deck);
  };
  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        render={
          <button
            type="button"
            data-ref={chip.kind}
            aria-label={`${describeChip(chip)}: switch to it…`}
            className={cn(CHIP, "cursor-pointer")}
            style={style}
          />
        }
      >
        {content}
      </DropdownMenuTrigger>
      <DropdownMenuContent align="start" className="w-auto min-w-44">
        <DropdownMenuItem className="text-xs" onClick={() => void switchTo()}>
          Switch to this branch
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
