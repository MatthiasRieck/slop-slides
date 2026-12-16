import { openUrl } from "@tauri-apps/plugin-opener";
import { type ComponentProps, createContext, useContext } from "react";
import Markdown, { type Components } from "react-markdown";
import remarkGfm from "remark-gfm";

import { withoutFrontmatter } from "../../lib/filePreview";
import { documentLinkTarget } from "../../lib/markdown";
import { dirname, fileUrl } from "../../lib/utils";
import { showError, useApp } from "../../store";
import { CodeFence } from "../chat/ChatMarkdown";

/** The folder of the document, workspace-relative, which its links and images start from. */
const Folder = createContext("");

/** A web address opens in the system's browser and a file of the workspace here; anything else does nothing. */
function DocumentLink({ href, children, title }: ComponentProps<"a">) {
  const folder = useContext(Folder);
  const open = (event: React.MouseEvent) => {
    event.preventDefault();
    const target = documentLinkTarget(href, useApp.getState().workspace?.path ?? null, folder);
    if (target?.kind === "url") void openUrl(target.url).catch(showError);
    else if (target?.kind === "file") void useApp.getState().openPath(target.path);
  };
  return (
    <a href={href} title={title ?? href} onClick={open} onAuxClick={open}>
      {children}
    </a>
  );
}

function DocumentImage({ src, alt, title }: ComponentProps<"img">) {
  const folder = useContext(Folder);
  const workspace = useApp((s) => s.workspace?.path ?? null);
  const rev = useApp((s) => s.fileRev);
  const target = documentLinkTarget(typeof src === "string" ? src : undefined, workspace, folder);
  const url = target?.kind === "file" ? fileUrl(target.path, `v=${rev}`) : target?.url;
  return <img src={url} alt={alt ?? ""} title={title} className="inline-block max-w-full rounded-md" />;
}

const COMPONENTS: Components = { a: DocumentLink, img: DocumentImage, pre: CodeFence };
const REMARK_PLUGINS = [remarkGfm];

/** A Markdown file as it reads. Its links and images are found from the folder it is in. */
export function MarkdownPreview({ path, text }: { path: string; text: string }) {
  return (
    <div className="h-full overflow-y-auto bg-background">
      <article className="markdown selectable mx-auto max-w-3xl px-8 py-6">
        <Folder.Provider value={dirname(path)}>
          <Markdown remarkPlugins={REMARK_PLUGINS} components={COMPONENTS}>
            {withoutFrontmatter(text)}
          </Markdown>
        </Folder.Provider>
      </article>
    </div>
  );
}
