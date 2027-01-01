import type { QueryClient } from "@tanstack/react-query";
import type { TableSummary } from "./tables-types";

export const unavailableTableToast = [
  "This table is no longer available.",
  { id: "table-unavailable" },
] as const;

/** Check the unfiltered directory only after a successful load on this visit. */
export function isMissingTable(
  directory: {
    isSuccess: boolean;
    isFetchedAfterMount: boolean;
    data: readonly Pick<TableSummary, "id">[] | undefined;
  },
  id: string | null,
) {
  return (
    id !== null &&
    directory.isSuccess &&
    directory.isFetchedAfterMount &&
    directory.data !== undefined &&
    !directory.data.some((table) => table.id === id)
  );
}

/** Remove the row before refetching so a slow or failed refresh can't leave it joinable. */
export function removeUnavailableTable(client: QueryClient, id: string) {
  const directory = { queryKey: ["tables-directory"] };
  client.setQueriesData<TableSummary[]>(directory, (tables) =>
    tables?.some((table) => table.id === id)
      ? tables.filter((table) => table.id !== id)
      : undefined,
  );
  void client.invalidateQueries(directory);
  void client.invalidateQueries({ queryKey: ["my-active-session"] });
}
