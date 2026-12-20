import { Fragment, useCallback, useEffect, useState, type ReactElement } from "react";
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

const MAX_AUTO_ROOM_RETRIES = 2;

export type TableRoom = {
  request: RoomMountRequest;
  catalog: RoomCatalog;
  preferences: MatchPreferences;
  choice: string;
  select: ((id: string) => Promise<void>) | undefined;
  onFailure: (reason: unknown) => void;
};

type RoomFailureState = {
  url: string;
  attempts: number;
  retrying: boolean;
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
  const [failure, setFailure] = useState<RoomFailureState | null>(null);
  const [mountKey, setMountKey] = useState(0);
  const url = request?.manifestUrl;

  useEffect(() => {
    if (!failure?.retrying || failure.url !== url) return;
    const delayMs = 800 * failure.attempts;
    const timer = window.setTimeout(() => {
      setMountKey((n) => n + 1);
      setFailure((current) =>
        current && current.url === failure.url
          ? { ...current, retrying: false }
          : current,
      );
    }, delayMs);
    return () => window.clearTimeout(timer);
  }, [failure, url]);

  const onFailure = useCallback((reason: unknown) => {
    console.error("Unable to load the selected 3D room", reason);
    if (!url) return;
    setFailure((current) => {
      const priorAttempts = current?.url === url ? current.attempts : 0;
      const nextAttempts = priorAttempts + 1;
      const canRetry = nextAttempts <= MAX_AUTO_ROOM_RETRIES;
      return { url, attempts: nextAttempts, retrying: canRetry };
    });
  }, [url]);

  const activeFailure = failure?.url === url ? failure : null;
  const exhausted = Boolean(
    activeFailure && !activeFailure.retrying && activeFailure.attempts > MAX_AUTO_ROOM_RETRIES,
  );

  if (pending || activeFailure?.retrying || (query.isFetching && !request)) {
    if (loading) return loading;
    return (
      <section className={s.emptyShell} aria-label="Loading room">
        <LoadingState label="Preparing table…">
          <LoadingShape width={260} height={36} />
        </LoadingState>
      </section>
    );
  }
  if (!catalog || !request || !choice || exhausted) {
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
                  setFailure(null);
                  setMountKey((n) => n + 1);
                  void query.refetch();
                }}
              >
                Retry
              </ActionButton>
              {catalog && pinned && (
                <ActionButton
                  onClick={() => {
                    void select("auto").then(() => {
                      setFailure(null);
                      setMountKey((n) => n + 1);
                    });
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
  return (
    <Fragment key={mountKey}>
      {children({ request, catalog, preferences, choice, select, onFailure })}
    </Fragment>
  );
}
