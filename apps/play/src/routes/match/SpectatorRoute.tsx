import { useEffect, useMemo, useState, type ReactElement } from "react";
import { useNavigate, useParams } from "react-router-dom";
import { useQuery } from "@tanstack/react-query";
import { ArrowLeft } from "lucide-react";
import type { PlayerObject } from "@spellwake/application-contracts";
import {
  designPixels,
  EmptyState,
  LoadingShape,
  LoadingState,
} from "@spellwake/ui";
import { useAccount } from "../../auth/AccountProvider";
import { ownerBearer } from "../../data/account";
import { ImmersiveFrame } from "../../components/shell/ImmersiveFrame";
import * as frame from "../../components/shell/frames.css";
import { useConnectedReplay } from "../../match/connected-replay";
import { useDemoReplay } from "../../match/demo-replay";
import type { ReplaySource } from "../../match/replay-sources";
import {
  buildBroadcastOverlayModel,
  MIN_SPECTATOR_DELAY_SECONDS,
  type SpectatorWindowPolicy,
} from "../../match/spectator-overlay";
import { seatBoard, type TableView } from "../../match/table-model";
import { useMatchTableSettings } from "../../match/use-match-table-settings";
import { CardInspectOverlay } from "./CardInspectOverlay";
import { FoldedStackBrowser, type StackBrowserCard } from "./FoldedStackBrowser";
import { MatchGlobalTrailing } from "./MatchGlobalTrailing";
import { PHASE_MAP, useLowerDock } from "./MatchPage";
import { MatchTable } from "./MatchTable";
import { SpectatorOverlay } from "./SpectatorOverlay";
import * as s from "./replay.css";

const ICON = designPixels(26);
const noop = (): void => undefined;

function ReadySpectator({
  source,
  onBack,
  serverPolicy,
}: {
  source: Extract<ReplaySource, { status: "ready" }>;
  onBack: () => void;
  serverPolicy: SpectatorWindowPolicy;
}): ReactElement {
  const dock = useLowerDock();
  const { preferences, roomRequest } = useMatchTableSettings();
  const snapshot = source.snapshot;
  const [showHands, setShowHands] = useState(false);
  const [inspectedCard, setInspectedCard] = useState<PlayerObject | null>(null);
  const [browsedPile, setBrowsedPile] = useState<{
    seatId: string;
    zone: "library" | "graveyard";
  } | null>(null);

  useEffect(() => {
    setInspectedCard(null);
    setBrowsedPile(null);
  }, [source.gameIndex, source.step, source.everyHand]);

  const canRevealHands =
    source.everyHand !== null && serverPolicy.revealHandsAfterDelay;

  useEffect(() => {
    if (!canRevealHands && showHands) {
      setShowHands(false);
      source.setEveryHand(false);
    }
  }, [canRevealHands, showHands, source]);

  const shownView: TableView | null = snapshot
    ? { kind: "seat", seatId: snapshot.viewerSeatId }
    : null;

  const policy: SpectatorWindowPolicy = useMemo(
    () => ({
      ...serverPolicy,
      revealHandsAfterDelay: canRevealHands,
    }),
    [serverPolicy, canRevealHands],
  );

  const overlayModel = useMemo(() => {
    if (!snapshot) return null;
    const turn = snapshot.turn;
    const phaseLabel = turn ? PHASE_MAP[turn.phase].label : "Opening";
    return buildBroadcastOverlayModel({
      eventTitle: source.title,
      roundLabel: `Game ${source.gameIndex + 1}`,
      formatLabel: "Live Spectate",
      turnNumber: turn ? Number(turn.number) || 1 : 1,
      phaseLabel,
      stackCount: snapshot.stack.length,
      policy,
      casterShowHandsToggle: source.everyHand === true && showHands,
      seats: snapshot.players.map((player) => {
        const board = seatBoard(snapshot, player.seatId);
        const handNames = board.hand
          .filter((card) => card.identity.kind === "known")
          .map((card) =>
            card.identity.kind === "known"
              ? card.identity.characteristics.name
              : "",
          )
          .filter(Boolean);
        return {
          seatId: player.seatId,
          playerName: source.seatNames.get(player.seatId) ?? "Player",
          life: Number(player.life) || 0,
          handCount: board.handCount,
          libraryCount: board.libraryCount,
          revealedHandNames: handNames,
          isActiveTurn: turn?.activeSeatIds.includes(player.seatId) ?? false,
        };
      }),
    });
  }, [
    snapshot,
    source.title,
    source.gameIndex,
    source.seatNames,
    source.everyHand,
    policy,
    showHands,
  ]);

  const pileCards = useMemo((): {
    title: string;
    cards: StackBrowserCard[];
  } | null => {
    if (!browsedPile || !snapshot) return null;
    const board = seatBoard(snapshot, browsedPile.seatId);
    const seatName = source.seatNames.get(browsedPile.seatId) ?? "Player";
    return {
      title: `${seatName} · ${browsedPile.zone === "library" ? "Library" : "Graveyard"}`,
      cards:
        browsedPile.zone === "library"
          ? Array.from({ length: board.libraryCount }, (_, idx) => ({
              id: `spec-lib-${browsedPile.seatId}-${idx}`,
              object: null,
              faceUp: false,
            }))
          : board.graveyard.map((obj) => ({
              id: obj.handle,
              object: obj,
              faceUp: obj.identity.kind === "known",
            })),
    };
  }, [browsedPile, snapshot, source.seatNames]);

  return (
    <>
      <ImmersiveFrame
        playersLabel="Players"
        trayHeight={dock.trayHeight}
        leading={
          <button
            type="button"
            className={frame.hudButton}
            aria-label="Leave spectator view"
            onClick={onBack}
          >
            <ArrowLeft size={ICON} aria-hidden="true" />
          </button>
        }
        trailing={<MatchGlobalTrailing iconSize={ICON} onLeaveTable={onBack} />}
      >
        {snapshot && shownView ? (
          <MatchTable
            snapshot={{
              ...snapshot,
              decisions: [],
              turn: snapshot.turn && { ...snapshot.turn, prioritySeatIds: [] },
            }}
            view={shownView}
            seatNames={source.seatNames}
            faceOf={source.faceOf}
            clearBottom={dock.clearBottom}
            graphicsQuality={preferences.graphicsQuality}
            cameraAngle={preferences.cameraAngle}
            fastMode={preferences.spikeFastMode}
            roomRequest={roomRequest}
            onCard={(obj) => setInspectedCard(obj)}
            onCardInspect={(obj) => setInspectedCard(obj)}
            onPile={(zone, seatId) => setBrowsedPile({ seatId, zone })}
          />
        ) : (
          <div className={s.reading}>
            <LoadingState label="Connecting to delayed spectator stream…">
              <LoadingShape width={260} height={36} />
            </LoadingState>
          </div>
        )}
      </ImmersiveFrame>
      {overlayModel && (
        <SpectatorOverlay
          model={overlayModel}
          canToggleHands={canRevealHands}
          onToggleHands={(next) => {
            if (!canRevealHands) return;
            setShowHands(next);
            source.setEveryHand(next);
          }}
        />
      )}
      <CardInspectOverlay
        object={inspectedCard}
        artUrl={inspectedCard ? source.faceOf(inspectedCard) : undefined}
        hasPriority={false}
        commandPending={false}
        onActivateAbility={noop}
        onClose={() => setInspectedCard(null)}
      />
      <FoldedStackBrowser
        open={pileCards !== null}
        title={pileCards?.title ?? ""}
        cards={pileCards?.cards ?? []}
        faceOf={source.faceOf}
        onSelectCard={(obj) => {
          setBrowsedPile(null);
          setInspectedCard(obj);
        }}
        onClose={() => setBrowsedPile(null)}
      />
    </>
  );
}

function PreviewSpectator(): ReactElement {
  const navigate = useNavigate();
  const source = useDemoReplay("steps");
  const previewPolicy = useMemo<SpectatorWindowPolicy>(
    () => ({
      allowSpectators: true,
      delaySeconds: MIN_SPECTATOR_DELAY_SECONDS,
      organizerZeroDelay: false,
      revealHandsAfterDelay: true,
      broadcastOverlayEnabled: true,
      isOrganizer: false,
    }),
    [],
  );
  if (source.status !== "ready") {
    return (
      <section className={s.empty} aria-label="Spectator">
        <EmptyState
          title="Spectator unavailable"
          description="No preview broadcast is available."
        />
      </section>
    );
  }
  return (
    <ReadySpectator
      source={source}
      serverPolicy={previewPolicy}
      onBack={() => void navigate("/league/standings")}
    />
  );
}

/** Mounted only after the server spectator stream window policy has explicitly authorized spectating. */
function AuthorizedConnectedSpectator({
  matchId,
  serverPolicy,
}: {
  matchId: string;
  serverPolicy: SpectatorWindowPolicy;
}): ReactElement {
  const navigate = useNavigate();
  const [gameIndex, setGameIndex] = useState(0);
  const source = useConnectedReplay(matchId, gameIndex, setGameIndex);
  if (source.status === "loading") {
    return (
      <section className={s.empty} aria-label="Loading spectator">
        <LoadingState label="Connecting to delayed spectator stream…">
          <LoadingShape width={260} height={36} />
        </LoadingState>
      </section>
    );
  }
  if (source.status !== "ready") {
    return (
      <section className={s.empty} aria-label="Spectator unavailable">
        <EmptyState
          title="Spectator unavailable"
          description={
            source.status === "missing"
              ? "This match has no broadcast stream available."
              : "This spectator stream is unavailable."
          }
        />
      </section>
    );
  }
  return (
    <ReadySpectator
      source={source}
      serverPolicy={serverPolicy}
      onBack={() => void navigate("/league/standings")}
    />
  );
}

function ConnectedSpectator({ matchId }: { matchId: string }): ReactElement {
  const { state, services } = useAccount();
  const owner =
    state.status === "ready" && state.session.accountId
      ? { ...state.session, accountId: state.session.accountId }
      : null;

  const streamWindow = useQuery({
    queryKey: ["spectator-window", owner?.accountId, matchId],
    enabled: !!owner && !!services,
    staleTime: 15_000,
    retry: 0,
    queryFn: async ({ signal }) => {
      if (!owner || !services) return null;
      return services.api.spectatorStreamWindow(
        await ownerBearer(services, owner),
        matchId,
        signal,
      );
    },
  });

  if (state.status === "loading") {
    return (
      <section className={s.empty} aria-label="Loading spectator">
        <LoadingState label="Checking spectator access…">
          <LoadingShape width={260} height={36} />
        </LoadingState>
      </section>
    );
  }
  if (!owner || !services) {
    return (
      <section className={s.empty} aria-label="Spectator unavailable">
        <EmptyState
          title="Sign in to spectate"
          description="Sign in with a registered Spellwake account to watch delayed spectator streams."
        />
      </section>
    );
  }
  if (streamWindow.isLoading) {
    return (
      <section className={s.empty} aria-label="Loading spectator">
        <LoadingState label="Verifying anti-snipe spectator delay…">
          <LoadingShape width={260} height={36} />
        </LoadingState>
      </section>
    );
  }
  // Fail closed whenever the server policy cannot be verified or explicitly refuses spectating.
  if (streamWindow.isError || streamWindow.data?.status !== "success") {
    const reason =
      streamWindow.data?.status === "fail"
        ? (Object.values(streamWindow.data.data)[0] ??
          "Spectating is unavailable for this match.")
        : streamWindow.data?.status === "error"
          ? streamWindow.data.message
          : "Couldn’t verify spectator permissions for this match.";
    return (
      <section className={s.empty} aria-label="Spectator unavailable">
        <EmptyState title="Spectator unavailable" description={reason} />
      </section>
    );
  }

  const win = streamWindow.data.data;
  const serverPolicy: SpectatorWindowPolicy = {
    allowSpectators: true,
    delaySeconds: win.delaySeconds,
    organizerZeroDelay: win.isOrganizer && win.delaySeconds === 0,
    revealHandsAfterDelay: win.revealHandsAfterDelay,
    broadcastOverlayEnabled: win.broadcastOverlayEnabled,
    isOrganizer: win.isOrganizer,
  };

  return (
    <AuthorizedConnectedSpectator
      matchId={matchId}
      serverPolicy={serverPolicy}
    />
  );
}

/** Delayed Live Spectator / Broadcast Caster route (`/spectate/:matchId`). */
export function SpectatorRoute(): ReactElement {
  const { matchId } = useParams();
  const isPreview = useAccount().state.status === "unconfigured";
  if (isPreview) return <PreviewSpectator />;
  if (!matchId) {
    return (
      <section className={s.empty} aria-label="Spectator unavailable">
        <EmptyState
          title="Choose a match to spectate"
          description="Open a match from League or an event bracket to watch with anti-snipe delay."
        />
      </section>
    );
  }
  return <ConnectedSpectator matchId={matchId} />;
}
