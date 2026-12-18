import type { LucideIcon } from "lucide-react";
import type { ReactNode } from "react";

import { Alert, AlertDescription } from "@/components/ui/alert";

/** A line over a file's preview about what it shows. */
export function PreviewNote({ icon: Icon, children }: { icon?: LucideIcon; children: ReactNode }) {
  return (
    <Alert role="note" className="shrink-0 rounded-none border-x-0 border-t-0 bg-muted/40 px-3 py-1.5">
      {Icon && <Icon />}
      <AlertDescription className="text-xs">{children}</AlertDescription>
    </Alert>
  );
}
