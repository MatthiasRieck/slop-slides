import { useMemo } from "react";

import { TableBody, TableCell, TableHead, TableHeader, TableRow } from "@/components/ui/table";
import { parseTable } from "../../lib/filePreview";
import { PreviewNote } from "./PreviewNote";

/** How many rows of a table show, its first line not counted: each is a row of the page. */
export const TABLE_ROWS = 1000;

/** A CSV or TSV file as a table, its first line as the heads of the columns, which stay in view. */
export function TablePreview({ text }: { text: string }) {
  const { rows, more } = useMemo(() => parseTable(text, TABLE_ROWS + 1), [text]);
  const [head = [], ...body] = rows;
  const columns = rows.reduce((most, row) => Math.max(most, row.length), 0);
  const cells = (row: string[]) => Array.from({ length: columns }, (_, at) => row[at] ?? "");
  return (
    <div className="flex h-full flex-col bg-background">
      {more && <PreviewNote>Showing the first {TABLE_ROWS.toLocaleString("en")} rows.</PreviewNote>}
      <div className="min-h-0 flex-1 overflow-auto">
        <table className="selectable w-max min-w-full text-xs">
          <TableHeader className="sticky top-0 bg-muted">
            <TableRow>
              {cells(head).map((cell, at) => (
                // biome-ignore lint/suspicious/noArrayIndexKey: a column is its place
                <TableHead key={at} className="h-8 px-3">
                  {cell}
                </TableHead>
              ))}
            </TableRow>
          </TableHeader>
          <TableBody>
            {body.map((row, line) => (
              // biome-ignore lint/suspicious/noArrayIndexKey: a row is its place
              <TableRow key={line}>
                {cells(row).map((cell, at) => (
                  // biome-ignore lint/suspicious/noArrayIndexKey: a column is its place
                  <TableCell key={at} className="max-w-96 truncate px-3 py-1.5" title={cell}>
                    {cell}
                  </TableCell>
                ))}
              </TableRow>
            ))}
          </TableBody>
        </table>
      </div>
    </div>
  );
}
