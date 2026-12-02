import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";

import type { TemplateSourceStatus, TemplateSummary } from "../../lib/api";
import { defaultSettings } from "../../lib/settings";
import { useApp } from "../../store";
import { lastError } from "../../store/errors";
import { backend, calls, type Handler, invoke, open as openDialog, settingsBackend } from "../../test/tauri";
import { TemplateSources } from "./TemplateSources";

const REPO = "https://github.com/acme/templates.git";
const FOLDER = "/Volumes/team/templates";
const BRAND: TemplateSummary = {
  id: "brand",
  title: "Brand",
  builtin: false,
  path: "/c/brand",
  source: REPO,
  slides: ["a"],
};

const fine = (source: string, templates: number): TemplateSourceStatus => ({ source, ok: true, detail: "", templates });

/** The settings kept by a backend that also says how the sources are doing. */
function withSources(initial: string[], extra: Record<string, Handler> = {}) {
  backend({
    ...settingsBackend({ templateSources: initial }),
    sync_template_sources: () => useApp.getState().settings.templateSources.map((source) => fine(source, 2)),
    list_templates: () => [BRAND],
    ...extra,
  });
  useApp.setState({ toasts: [], templates: undefined, settings: { ...defaultSettings(), templateSources: initial } });
}

const field = () => screen.getByRole("textbox", { name: "Repository URL or folder path" }) as HTMLInputElement;
const named = () => within(screen.getByRole("list", { name: "Template sources" })).getAllByRole("listitem");
const patches = () => calls("update_settings").map((args) => args.patch);

beforeEach(() => {
  invoke.mockReset();
  openDialog.mockReset();
});

describe("TemplateSources", () => {
  it("has none to list at first, and nothing to update", () => {
    withSources([]);
    render(<TemplateSources />);
    expect(screen.getByRole("heading", { name: "Template sources" })).toBeTruthy();
    expect(screen.getByText(/new decks take the latest version/)).toBeTruthy();
    expect(screen.queryByRole("list", { name: "Template sources" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Update now" })).toBeNull();
    expect((screen.getByRole("button", { name: "Add" }) as HTMLButtonElement).disabled).toBe(true);
  });

  it("adds a repository by its URL, pulls it at once and says what it has", async () => {
    withSources([]);
    useApp.setState({ templates: [] });
    render(<TemplateSources />);
    fireEvent.change(field(), { target: { value: `  ${REPO} ` } });
    fireEvent.click(screen.getByRole("button", { name: "Add" }));
    await screen.findByText("2 templates, up to date");
    expect(patches()).toEqual([{ templateSources: [REPO] }]);
    expect(useApp.getState().settings.templateSources).toEqual([REPO]);
    expect(named().map((item) => item.firstElementChild?.firstElementChild?.textContent)).toEqual([REPO]);
    expect(calls("sync_template_sources")).toHaveLength(1);
    expect(field().value).toBe("");
    // The pickers that had the templates have the source's now.
    await waitFor(() => expect(useApp.getState().templates).toEqual([BRAND]));
  });

  it("keeps the words and says why when they name no source", async () => {
    withSources([REPO], {
      update_settings: () => {
        throw "A template source is a folder's full path or a git repository's URL, which \"templates\" is not.";
      },
    });
    render(<TemplateSources />);
    fireEvent.change(field(), { target: { value: "templates" } });
    fireEvent.submit(field().form!);
    await waitFor(() => expect(lastError(useApp.getState())).toMatch(/which "templates" is not/));
    expect(field().value).toBe("templates");
    expect(named()).toHaveLength(1);
    expect(calls("sync_template_sources")).toEqual([]);
  });

  it("does not name a source twice", async () => {
    withSources([REPO]);
    render(<TemplateSources />);
    fireEvent.change(field(), { target: { value: REPO } });
    fireEvent.submit(field().form!);
    await waitFor(() => expect(field().value).toBe(""));
    expect(patches()).toEqual([]);
  });

  it("adds a folder picked in a dialog, after the ones there are", async () => {
    withSources([REPO]);
    openDialog.mockResolvedValue(FOLDER);
    render(<TemplateSources />);
    fireEvent.click(screen.getByRole("button", { name: "Add folder…" }));
    await waitFor(() => expect(named()).toHaveLength(2));
    expect(openDialog).toHaveBeenCalledWith(
      expect.objectContaining({ directory: true, title: "Choose a folder of templates" }),
    );
    expect(patches()).toEqual([{ templateSources: [REPO, FOLDER] }]);

    openDialog.mockResolvedValue(null);
    fireEvent.click(screen.getByRole("button", { name: "Add folder…" }));
    await waitFor(() => expect(openDialog).toHaveBeenCalledTimes(2));
    expect(patches()).toHaveLength(1);
  });

  it("updates every source on request and says which could not be reached", async () => {
    withSources([REPO, FOLDER, "/empty"], {
      sync_template_sources: () => [
        { source: REPO, ok: false, detail: "fatal: unable to access the repository", templates: 3 },
        { source: FOLDER, ok: false, detail: "/Volumes/team/templates is not a folder.", templates: 0 },
        fine("/empty", 0),
      ],
    });
    render(<TemplateSources />);
    // Nothing is asked just for looking at the settings.
    expect(calls("sync_template_sources")).toEqual([]);
    expect(screen.queryByRole("status")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Update now" }));
    await waitFor(() => expect(screen.getAllByRole("status")).toHaveLength(3));
    expect(screen.getAllByRole("status").map((status) => status.textContent)).toEqual([
      "3 templates from the last update. fatal: unable to access the repository",
      "/Volumes/team/templates is not a folder.",
      "No templates found",
    ]);
    expect(screen.getAllByRole("status")[0]!.className).toContain("text-destructive");
    expect(screen.getAllByRole("status")[2]!.className).not.toContain("text-destructive");
    expect((screen.getByRole("button", { name: "Update now" }) as HTMLButtonElement).disabled).toBe(false);
    // The templates were not on show anywhere: they are read when they are.
    expect(calls("list_templates")).toEqual([]);
  });

  it("removes a source, leaving the others in their order", async () => {
    withSources([REPO, FOLDER, "/third"]);
    render(<TemplateSources />);
    fireEvent.click(screen.getByRole("button", { name: `Remove ${FOLDER}` }));
    await waitFor(() => expect(named()).toHaveLength(2));
    expect(patches()).toEqual([{ templateSources: [REPO, "/third"] }]);
  });
});
