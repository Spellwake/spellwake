import { Fragment, useCallback, useEffect, useMemo, useState, type ReactElement } from "react";
import type { RoomCatalog, RoomMountRequest } from "@spellwake/game-scene";
import {
  ActionButton,
  EmptyState,
  LoadingShape,
  LoadingState,
} from "@spellwake/ui";
import type { MatchPreferences } from "../../match/table-panels";
import { resolveRoomMountRequest, resolveSceneAssetBaseUrl, type RoomResolveOptions } from "../../match/scene-rooms";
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
  const { preferences, catalog, request: selected, query, choice, select } =
    useMatchTableSettings(options, !pending);
  const [failure, setFailure] = useState<RoomFailureState | null>(null);
  const [mountKey, setMountKey] = useState(0);
  const [skipped, setSkipped] = useState<readonly string[]>([]);
  const request = useMemo(() => {
    if (!catalog || !choice || !selected || !skipped.includes(selected.manifestUrl)) return selected;
    const base = resolveSceneAssetBaseUrl();
    const rooms = catalog.rooms.filter(room => {
      const candidate = resolveRoomMountRequest(room.id, catalog, base, options);
      return candidate && !skipped.includes(candidate.manifestUrl);
    });
    // A broken asset should never change a stored preference.
    return resolveRoomMountRequest("auto", { ...catalog, rooms, defaultRoomId: rooms[0]?.id }, base, options) ?? selected;
  }, [catalog, choice, selected, skipped, options.seed, options.seatCount]);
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

  useEffect(() => {
    if (!exhausted || !url) return;
    if (!skipped.includes(url)) {
      setSkipped(previous => [...previous, url]);
      return;
    }
    const online = () => {
      setSkipped([]);
      setFailure(null);
      setMountKey(n => n + 1);
      void query.refetch();
    };
    window.addEventListener("online", online);
    return () => window.removeEventListener("online", online);
  }, [exhausted, url, skipped, query.refetch]);

  if (pending || (exhausted && url && !skipped.includes(url)) || activeFailure?.retrying || (query.isFetching && !request)) {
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
              <ActionButton treatment="compact-form" onClick={onBack}>Back</ActionButton>
              {catalog && pinned && (
                <ActionButton
                  treatment="compact-form"
                  onClick={() => {
                    void select("auto").then(() => {
                      setSkipped([]);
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
