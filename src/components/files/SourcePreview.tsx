import { css } from "@codemirror/lang-css";
import { html } from "@codemirror/lang-html";
import { javascript } from "@codemirror/lang-javascript";
import { json } from "@codemirror/lang-json";
import { markdown } from "@codemirror/lang-markdown";
import { python } from "@codemirror/lang-python";
import { yaml } from "@codemirror/lang-yaml";
import { foldGutter, foldKeymap, syntaxHighlighting } from "@codemirror/language";
import { openSearchPanel, search, searchKeymap } from "@codemirror/search";
import { Compartment, EditorState, type Extension } from "@codemirror/state";
import { EditorView, keymap, lineNumbers } from "@codemirror/view";
import { classHighlighter } from "@lezer/highlight";
import { useEffect, useRef } from "react";

import { languageOf, type SourceLanguage } from "../../lib/filePreview";
import { isMod } from "../../lib/keys";
import { basename } from "../../lib/utils";
import { editorTheme, replaceText } from "../code/sourceEditor";

const LANGUAGES: Record<SourceLanguage, () => Extension> = {
  html: () => html(),
  css: () => css(),
  javascript: () => javascript({ jsx: true }),
  typescript: () => javascript({ jsx: true, typescript: true }),
  json: () => json(),
  markdown: () => markdown(),
  python: () => python(),
  yaml: () => yaml(),
};

const wrapping = (on: boolean): Extension => (on ? EditorView.lineWrapping : []);

/**
 * A file's text to read, with its lines numbered and colored as the language its name tells.
 * ⌘F searches it, wherever the focus is. Text read again from disk keeps the place scrolled to.
 */
export function SourcePreview({ path, text, wrap }: { path: string; text: string; wrap: boolean }) {
  const host = useRef<HTMLDivElement>(null);
  const viewRef = useRef<EditorView | null>(null);
  const wrapCompartment = useRef(new Compartment());
  /** What the editor starts with; changes to either go to it in the effects below. */
  const first = useRef({ text, wrap });

  useEffect(() => {
    if (!host.current) return;
    const language = languageOf(path);
    const view = new EditorView({
      parent: host.current,
      state: EditorState.create({
        doc: first.current.text,
        extensions: [
          EditorState.readOnly.of(true),
          // Not a text field: no caret, and the keys of the app go on working. Tab still reaches it, to scroll.
          EditorView.editable.of(false),
          EditorView.contentAttributes.of({ tabindex: "0", "aria-label": `Contents of ${basename(path)}` }),
          lineNumbers(),
          foldGutter(),
          search({ top: true }),
          keymap.of([...searchKeymap, ...foldKeymap]),
          syntaxHighlighting(classHighlighter),
          language ? LANGUAGES[language]() : [],
          wrapCompartment.current.of(wrapping(first.current.wrap)),
          editorTheme,
        ],
      }),
    });
    viewRef.current = view;
    const onKey = (event: KeyboardEvent) => {
      if (event.defaultPrevented || !isMod(event) || event.shiftKey || event.altKey) return;
      if (event.key.toLowerCase() !== "f") return;
      event.preventDefault();
      openSearchPanel(view);
    };
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("keydown", onKey);
      view.destroy();
      viewRef.current = null;
    };
  }, [path]);

  useEffect(() => {
    if (viewRef.current) replaceText(viewRef.current, text);
  }, [text]);

  useEffect(() => {
    viewRef.current?.dispatch({ effects: wrapCompartment.current.reconfigure(wrapping(wrap)) });
  }, [wrap]);

  return <div ref={host} className="selectable h-full overflow-hidden bg-background" />;
}
