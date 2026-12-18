import { useEffect, useState } from "react";

import { api, errorMessage, type FileText, type OpenedFile } from "../../lib/api";
import { useApp } from "../../store";

/**
 * The text of `file` as it is on disk, read again whenever the file changes, what was read before
 * staying until then. Nothing is read while not `wanted`. `file` is the same for as long as what
 * calls this is mounted.
 */
export function useFileText(file: OpenedFile, wanted: boolean): { read: FileText | null; error: string | null } {
  const rev = useApp((s) => s.fileRev);
  const [state, setState] = useState<{ read: FileText | null; error: string | null }>({ read: null, error: null });
  // biome-ignore lint/correctness/useExhaustiveDependencies: a new `rev` is a file that changed
  useEffect(() => {
    if (!wanted) return;
    let cancelled = false;
    api
      .readFileText(file.path)
      .then((read) => !cancelled && setState({ read, error: null }))
      .catch((error) => !cancelled && setState({ read: null, error: errorMessage(error) }));
    return () => {
      cancelled = true;
    };
  }, [file.path, wanted, rev]);
  return state;
}
