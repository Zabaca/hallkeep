import type { ReactNode } from "react";
import type { Load } from "../lib/load.ts";
import { type Empty, Loaded } from "./Loaded.tsx";
import { Name, type Named } from "./Name.tsx";
import "./DataTable.css";

export interface Column<T> {
  id: string;
  head: string;
  cell: (row: T) => ReactNode;
}

/**
 * Things in columns that line up; on a phone each becomes a few lines. The roles are written
 * out because the layout changes the display of every part, which drops them in some browsers.
 * React Aria's table would add arrow keys and 16 KB; a table that only shows and opens does
 * not need them.
 */
export function DataTable<T extends Named & { id: string }>({
  label,
  head,
  columns,
  of,
  empty,
  selected,
  onOpen,
}: {
  label: string;
  /** The heading of the first column, which holds each thing's name. */
  head: string;
  columns: Column<T>[];
  of: Load<T[]>;
  empty: Empty;
  selected?: string | undefined;
  onOpen?: ((id: string) => void) | undefined;
}) {
  return (
    <Loaded of={of} what={label.toLowerCase()} empty={empty} rows={5}>
      {(rows) => (
        <div className="table-box">
          {/* biome-ignore lint/a11y/noRedundantRoles: see above */}
          <table
            role="table"
            className="table"
            style={{ "--columns": columns.length } as React.CSSProperties}
          >
            <caption className="visually-hidden">{label}</caption>
            {/* biome-ignore lint/a11y/noRedundantRoles: see above */}
            <thead role="rowgroup">
              {/* biome-ignore lint/a11y/noRedundantRoles: see above */}
              <tr role="row">
                {/* biome-ignore lint/a11y/noRedundantRoles: see above */}
                <th role="columnheader" scope="col">
                  {head}
                </th>
                {columns.map((column) => (
                  // biome-ignore lint/a11y/noRedundantRoles: see above
                  <th role="columnheader" scope="col" key={column.id}>
                    {column.head}
                  </th>
                ))}
              </tr>
            </thead>
            {/* biome-ignore lint/a11y/noRedundantRoles: see above */}
            <tbody role="rowgroup">
              {rows.map((row) => (
                // biome-ignore lint/a11y/noRedundantRoles: see above
                <tr role="row" key={row.id} data-selected={selected === row.id || undefined}>
                  <th role="rowheader" scope="row">
                    {onOpen === undefined ? (
                      <Name kind={row.kind} name={row.name} />
                    ) : (
                      <button
                        type="button"
                        className="table-open"
                        data-thing={row.id}
                        aria-current={selected === row.id || undefined}
                        onClick={() => onOpen(row.id)}
                      >
                        <Name kind={row.kind} name={row.name} />
                      </button>
                    )}
                  </th>
                  {columns.map((column) => (
                    // biome-ignore lint/a11y/noRedundantRoles: see above
                    <td role="cell" key={column.id}>
                      {column.cell(row)}
                    </td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </Loaded>
  );
}
