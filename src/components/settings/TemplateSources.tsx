import { CircleAlert, CircleCheck, FolderPlus, Plus, RefreshCw, X } from "lucide-react";
import { useState } from "react";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Item, ItemContent, ItemDescription, ItemFooter, ItemTitle } from "@/components/ui/item";
import { Spinner } from "@/components/ui/spinner";

import { api, type TemplateSourceStatus } from "../../lib/api";
import { showError, useApp } from "../../store";
import { pickFolder } from "../openDialogs";

/** How a source is doing, in a few words. */
function statusText(status: TemplateSourceStatus): string {
  const count = status.templates === 1 ? "1 template" : `${status.templates} templates`;
  if (status.ok) return status.templates > 0 ? `${count}, up to date` : "No templates found";
  // A repository out of reach: its last copy is still what the templates are.
  return status.templates > 0 ? `${count} from the last update. ${status.detail}` : status.detail;
}

/**
 * The settings' template sources: folders and git repositories whose templates are offered next to
 * the user's own. They are read where they are, a repository after pulling it, so whoever keeps a
 * source changes a template once and every deck made from it afterwards has the new version.
 */
export function TemplateSources() {
  const sources = useApp((s) => s.settings.templateSources);
  const [draft, setDraft] = useState("");
  /** How each source did when it was last asked here; none until then. */
  const [status, setStatus] = useState<Record<string, TemplateSourceStatus>>({});
  const [syncing, setSyncing] = useState(false);

  /** Asks every source for what it has now, then has the pickers read the templates again. */
  const sync = async () => {
    setSyncing(true);
    try {
      const all = await api.syncTemplateSources();
      setStatus(Object.fromEntries((Array.isArray(all) ? all : []).map((s) => [s.source, s])));
      if (useApp.getState().templates !== undefined) await useApp.getState().refreshTemplates();
    } catch (error) {
      showError(error);
    } finally {
      setSyncing(false);
    }
  };

  /** Adds `source` and asks it at once: a repository that cannot be cloned says so here. */
  const add = async (source: string) => {
    const named = source.trim();
    if (!named || syncing) return false;
    const known = useApp.getState().settings.templateSources;
    if (known.includes(named)) return true;
    await useApp.getState().updateSettings({ templateSources: [...known, named] });
    // Refused (it is neither a full path nor a URL): the error says so, and the words stay.
    if (!useApp.getState().settings.templateSources.includes(named)) return false;
    await sync();
    return true;
  };

  const remove = (source: string) =>
    useApp.getState().updateSettings({ templateSources: sources.filter((s) => s !== source) });

  const submit = async (event: React.FormEvent) => {
    event.preventDefault();
    if (await add(draft)) setDraft("");
  };

  const addFolder = async () => {
    try {
      const folder = await pickFolder("Choose a folder of templates");
      if (folder) await add(folder);
    } catch (error) {
      showError(error);
    }
  };

  return (
    <Item>
      <ItemContent>
        <ItemTitle role="heading" aria-level={4}>
          Template sources
        </ItemTitle>
        <ItemDescription className="line-clamp-none text-xs">
          Folders and git repositories of templates to offer next to your own: one folder per template with its
          deck.html, or a deck.html at the top. A repository is pulled when the templates are listed and whenever a deck
          is made from one of its templates, so new decks take the latest version.
        </ItemDescription>
      </ItemContent>
      <ItemFooter className="flex-col items-stretch gap-2">
        {sources.length > 0 && (
          <ul aria-label="Template sources" className="flex flex-col gap-1">
            {sources.map((source) => {
              const known = status[source];
              return (
                <li key={source} className="flex items-start gap-2 rounded-md border bg-muted px-2 py-1">
                  <div className="min-w-0 flex-1">
                    <div title={source} className="selectable truncate font-mono text-xs">
                      {source}
                    </div>
                    {known && (
                      <p
                        role="status"
                        className={`flex items-start gap-1 text-2xs ${known.ok ? "text-muted-foreground" : "text-destructive"}`}
                      >
                        {known.ok ? (
                          <CircleCheck className="mt-0.5 size-3 shrink-0" />
                        ) : (
                          <CircleAlert className="mt-0.5 size-3 shrink-0" />
                        )}
                        <span className="selectable min-w-0 break-words">{statusText(known)}</span>
                      </p>
                    )}
                  </div>
                  <Button
                    variant="ghost"
                    size="icon-2xs"
                    aria-label={`Remove ${source}`}
                    tooltip="Remove this source"
                    onClick={() => void remove(source)}
                  >
                    <X className="size-3.5" />
                  </Button>
                </li>
              );
            })}
          </ul>
        )}
        <form onSubmit={(event) => void submit(event)} className="flex items-center gap-2">
          <Input
            size="sm"
            aria-label="Repository URL or folder path"
            placeholder="https://github.com/you/templates.git, or a folder's path"
            value={draft}
            onChange={(event) => setDraft(event.target.value)}
            className="min-w-0 flex-1 font-mono"
          />
          <Button type="submit" variant="outline" size="xs" disabled={!draft.trim() || syncing}>
            <Plus data-icon="inline-start" />
            Add
          </Button>
        </form>
        <div className="flex items-center gap-2">
          <Button variant="outline" size="xs" disabled={syncing} onClick={() => void addFolder()}>
            <FolderPlus data-icon="inline-start" />
            Add folder…
          </Button>
          {sources.length > 0 && (
            <Button
              variant="outline"
              size="xs"
              disabled={syncing}
              aria-busy={syncing || undefined}
              onClick={() => void sync()}
            >
              {syncing ? (
                <Spinner aria-hidden="true" data-icon="inline-start" className="size-3" />
              ) : (
                <RefreshCw data-icon="inline-start" />
              )}
              Update now
            </Button>
          )}
        </div>
      </ItemFooter>
    </Item>
  );
}
