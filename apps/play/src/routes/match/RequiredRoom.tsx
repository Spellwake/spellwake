import { useCallback, useState, type ReactElement } from "react";
import type { RoomCatalog, RoomMountRequest } from "@spellwake/game-scene";
import {
  ActionButton,
  EmptyState,
  LoadingShape,
  LoadingState,
} from "@spellwake/ui";
import type { MatchPreferences } from "../../match/table-panels";
import type { RoomResolveOptions } from "../../match/scene-rooms";
import { useMatchTableSettings } from "../../match/use-match-table-settings";
import * as s from "./match.css";

export type TableRoom = {
  request: RoomMountRequest;
  catalog: RoomCatalog;
  preferences: MatchPreferences;
  choice: string;
  select: ((id: string) => Promise<void>) | undefined;
  onFailure: (reason: unknown) => void;
};

/** Keep table controls unmounted when the selected room is unavailable. */
export function RequiredRoom({
  children,
  loading,
  pending = false,
  onBack,
  ...options
}: RoomResolveOptions & {
  onBack: () => void;
  loading?: ReactElement;
  /** Wait for the reservation before resolving its room. */
  pending?: boolean;
  children: (room: TableRoom) => ReactElement;
}): ReactElement {
  const { preferences, catalog, request, query, choice, select } =
    useMatchTableSettings(options, !pending);
  const [failed, setFailed] = useState<string | null>(null);
  const url = request?.manifestUrl;
  const onFailure = useCallback((reason: unknown) => {
    console.error("Unable to load the selected 3D room", reason);
    if (url) setFailed(url);
  }, [url]);

  if (pending || (query.isFetching && !request)) {
    if (loading) return loading;
    return (
      <section className={s.emptyShell} aria-label="Loading room">
        <LoadingState label="Preparing table…">
          <LoadingShape width={260} height={36} />
        </LoadingState>
      </section>
    );
  }
  if (!catalog || !request || !choice || failed === url) {
    const pinned = select && choice && choice !== "auto";
    return (
      <section className={s.emptyShell} aria-label="Room unavailable">
        <EmptyState
          title="Room unavailable"
          illustration="tables"
          action={
            <div className={s.decisionRow}>
              <ActionButton onClick={onBack}>Back</ActionButton>
              <ActionButton
                onClick={() => {
                  void query.refetch().then(() => setFailed(null));
                }}
              >
                Retry
              </ActionButton>
              {catalog && pinned && (
                <ActionButton
                  onClick={() => {
                    void select("auto").then(() => setFailed(null));
                  }}
                >
                  Use automatic selection
                </ActionButton>
              )}
            </div>
          }
        />
      </section>
    );
  }
  return children({ request, catalog, preferences, choice, select, onFailure });
}
