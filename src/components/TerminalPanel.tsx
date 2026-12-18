import { Plus, SquareTerminal, X } from "lucide-react";
import { useEffect, useRef } from "react";

import { Button } from "@/components/ui/button";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { keepFocus } from "@/lib/focus";
import { SHELL_SHORTCUTS } from "../lib/shellKeys";
import { TERMINAL_SHORTCUTS } from "../lib/terminalKeys";
import { cn } from "../lib/utils";
import { useApp } from "../store";
import { type TerminalTab, terminalName } from "../store/terminal";
import { openScreen, type Screen } from "./terminal/screen";

/**
 * The terminals under the slides, each in a tab of its own with a shell in the open deck's folder.
 * All of them run at once: one behind another tab, or with the panel hidden, goes on working.
 */
export function TerminalPanel() {
  const terminals = useApp((s) => s.terminals);
  const shown = useApp((s) => s.terminal);
  return (
    <Tabs
      value={shown}
      onValueChange={(value) => useApp.getState().showTerminal(value as number)}
      className="h-full min-h-0 gap-0 bg-background"
    >
      <div className="flex h-9 shrink-0 items-center gap-1 border-b px-2">
        <TerminalTabs terminals={terminals} shown={shown} />
        <Button
          variant="tool"
          size="icon-xs"
          tooltip="New terminal"
          shortcut={TERMINAL_SHORTCUTS.new}
          onClick={() => useApp.getState().newTerminal()}
        >
          <Plus className="size-4" />
        </Button>
        <div className="flex-1" />
        <Button
          variant="tool"
          size="icon-xs"
          tooltip="Hide the terminal"
          shortcut={SHELL_SHORTCUTS.terminal}
          onClick={() => useApp.getState().setTerminalOpen(false)}
        >
          <X className="size-4" />
        </Button>
      </div>
      <div className="min-h-0 flex-1">
        {terminals.map((tab) => (
          // Those behind the one shown are hidden, not gone: their shells run on.
          <TabsContent key={tab.id} value={tab.id} keepMounted tabIndex={-1} className="h-full">
            <TerminalScreen id={tab.id} shown={tab.id === shown} />
          </TabsContent>
        ))}
      </div>
    </Tabs>
  );
}

/** The terminals' tabs. The arrows go from one to the next; more than fit scroll sideways. */
function TerminalTabs({ terminals, shown }: { terminals: TerminalTab[]; shown: number | null }) {
  const ref = useRef<HTMLDivElement>(null);
  // biome-ignore lint/correctness/useExhaustiveDependencies: brings the tab shown into view whenever it or the tabs change
  useEffect(() => {
    ref.current?.querySelector('[aria-selected="true"]')?.scrollIntoView?.({ block: "nearest", inline: "nearest" });
  }, [shown, terminals.length]);
  return (
    <TabsList
      ref={ref}
      aria-label="Terminals"
      className="no-scrollbar w-auto min-w-0 justify-start gap-1 overflow-x-auto overflow-y-hidden rounded-none bg-transparent p-0 group-data-horizontal/tabs:h-auto"
    >
      {terminals.map((tab) => (
        <Tab key={tab.id} tab={tab} active={tab.id === shown} />
      ))}
    </TabsList>
  );
}

/** One terminal's tab. Its close button shows in the place of its icon, as on the sidebar's tabs; a middle click closes it too. */
function Tab({ tab, active }: { tab: TerminalTab; active: boolean }) {
  const name = terminalName(tab);
  const close = () => void useApp.getState().closeTerminal(tab.id);
  return (
    <div
      className={cn(
        "group relative flex shrink-0 items-center rounded-md text-xs font-medium text-muted-foreground hover:bg-muted hover:text-foreground",
        active && "bg-muted text-foreground",
      )}
    >
      <TabsTrigger
        value={tab.id}
        title={name}
        onMouseDown={keepFocus}
        // The tab shown already: the press still goes to its terminal.
        onClick={() => useApp.getState().showTerminal(tab.id)}
        onAuxClick={(event) => {
          if (event.button !== 1) return;
          event.preventDefault();
          close();
        }}
        className="h-auto flex-none gap-1.5 border-0 py-1 pr-2.5 pl-2 text-xs text-inherit data-active:bg-transparent data-active:text-inherit data-active:shadow-none dark:text-inherit dark:data-active:bg-transparent dark:data-active:text-inherit [&_svg:not([class*='size-'])]:size-3.5"
      >
        <SquareTerminal className="group-focus-within:invisible group-hover:invisible" />
        <span className="max-w-48 truncate">{name}</span>
      </TabsTrigger>
      <Button
        variant="ghost"
        size="icon-2xs"
        tooltip={`Close ${name}`}
        onClick={close}
        className="absolute left-1.5 size-4.5 rounded-sm opacity-0 hover:bg-foreground/10 focus-visible:opacity-100 group-focus-within:opacity-100 group-hover:opacity-100 [&_svg:not([class*='size-'])]:size-3.5"
      >
        <X />
      </Button>
    </div>
  );
}

/** The terminal `id` itself. Its shell starts with it, and ends when it is taken away. */
function TerminalScreen({ id, shown }: { id: number; shown: boolean }) {
  const host = useRef<HTMLDivElement>(null);
  const screen = useRef<Screen | null>(null);
  useEffect(() => {
    const app = useApp.getState;
    const opened = openScreen(host.current!, {
      started: (shell) => app().updateTerminal(id, { shell }),
      titled: (title) => app().updateTerminal(id, { title }),
      done: () => app().removeTerminal(id),
      asked: (what) => (what === "new" ? app().newTerminal() : app().stepTerminal(what === "next" ? 1 : -1)),
    });
    screen.current = opened;
    return () => {
      screen.current = null;
      opened.dispose();
    };
  }, [id]);

  const open = useApp((s) => s.terminalOpen);
  const presenting = useApp((s) => s.presenting);
  const focus = useApp((s) => s.terminalFocus);
  // biome-ignore lint/correctness/useExhaustiveDependencies: `focus` is a request, made by changing
  useEffect(() => {
    if (!shown || !open) return;
    // A frame later the panel and the tab are there to take it.
    const frame = requestAnimationFrame(() => screen.current?.focus());
    return () => cancelAnimationFrame(frame);
  }, [shown, open, focus]);
  // The show's keys are the show's, not the terminal's under it.
  useEffect(() => {
    const focused = document.activeElement;
    if (presenting && focused instanceof HTMLElement && host.current?.contains(focused)) focused.blur();
  }, [presenting]);

  return (
    <div className="h-full py-1.5 pl-3">
      <div ref={host} className="h-full overflow-hidden font-mono" />
    </div>
  );
}
