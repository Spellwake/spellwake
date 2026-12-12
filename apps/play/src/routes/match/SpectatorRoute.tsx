import { useEffect, useMemo, useState, type ReactElement } from "react";
import { useNavigate, useParams } from "react-router-dom";
import { useQuery } from "@tanstack/react-query";
import { ArrowLeft } from "@spellwake/ui/icons";
import type { PlayerObject } from "@spellwake/application-contracts";
import {
  designPixels,
  EmptyState,
} from "@spellwake/ui";
import { useAccount } from "../../auth/AccountProvider";
import { ownerBearer } from "../../data/account";
import { ImmersiveFrame } from "../../components/shell/ImmersiveFrame";
import { SpellwakeLogo } from "../../components/shell/SpellwakeLogo";
import { useConnectedSpectator } from "../../match/connected-spectator";
import type { ReplaySource } from "../../match/replay-sources";
import {
  buildBroadcastOverlayModel,
  type SpectatorWindowPolicy,
} from "../../match/spectator-overlay";
import { seatBoard, type TableView } from "../../match/table-model";
import { RequiredRoom, type TableRoom } from "./RequiredRoom";
import { CardInspectOverlay } from "./CardInspectOverlay";
import { FoldedStackBrowser, type StackBrowserCard } from "./FoldedStackBrowser";
import { MatchGlobalTrailing } from "./MatchGlobalTrailing";
import { FireflySwarmCanvas } from "./FireflySwarmCanvas";
import { MatchLoadingScreen } from "./MatchLoadingScreen";
import { PHASE_MAP } from "../../match/phase-map";
import { useLowerDock } from "./MatchPage";
import { MatchTable } from "./MatchTable";
import { SpectatorOverlay } from "./SpectatorOverlay";
import * as hud from "./match-hud.css";
import * as loadingStyles from "./match-loading.css";
import * as s from "./replay.css";

const ICON = designPixels(22);
const noop = (): void => undefined;

function SpectatorConnectingScreen({ label }: { label: string }): ReactElement {
  return (
    <div
      className={loadingStyles.overlay}
      data-ready="false"
      role="status"
      aria-live="polite"
      aria-label={label}
    >
      <FireflySwarmCanvas active className={loadingStyles.firefliesCanvas} />
      <div className={loadingStyles.inner}>
        <header className={loadingStyles.header}>
          <div className={loadingStyles.logoWrap} aria-hidden="true">
            <SpellwakeLogo active mode="loader" className={loadingStyles.logo} />
          </div>
          <p className={loadingStyles.subtitle}>{label}</p>
        </header>
      </div>
    </div>
  );
}

function ReadySpectator({
  room,
  source,
  onBack,
  serverPolicy,
}: {
  source: Extract<ReplaySource, { status: "ready" }>;
  room: TableRoom;
  onBack: () => void;
  serverPolicy: SpectatorWindowPolicy;
}): ReactElement {
  const dock = useLowerDock();
  const snapshot = source.snapshot;
  const { preferences, request: roomRequest } = room;
  const [showHands, setShowHands] = useState(false);
  const [tableReady, setTableReady] = useState(false);
  const [loadProgress, setLoadProgress] = useState(0.14);
  const handleLoadProgress = (fraction: number): void => {
    setLoadProgress((curr) =>
      Math.max(curr, 0.16 + Math.min(1, Math.max(0, fraction)) * 0.78),
    );
  };
  const [inspectedCard, setInspectedCard] = useState<PlayerObject | null>(null);
  const [browsedPile, setBrowsedPile] = useState<{
    seatId: string;
    zone: "library" | "graveyard" | "exile";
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
    const parsedTurn = turn ? Number(turn.number) : NaN;
    return buildBroadcastOverlayModel({
      eventTitle: source.title,
      roundLabel: `Game ${source.gameIndex + 1}`,
      formatLabel: "",
      turnNumber: Number.isFinite(parsedTurn) ? parsedTurn : 0,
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
        const parsedLife = Number(player.life);
        return {
          seatId: player.seatId,
          playerName: source.seatNames.get(player.seatId) ?? "",
          life: Number.isFinite(parsedLife) ? parsedLife : 0,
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
    const seatName = source.seatNames.get(browsedPile.seatId) ?? "";
    const zoneLabel = browsedPile.zone === "library" ? "Library" : browsedPile.zone === "exile" ? "Exile" : "Graveyard";
    return {
      title: seatName ? `${seatName} · ${zoneLabel}` : zoneLabel,
      cards:
        browsedPile.zone === "library"
          ? Array.from({ length: board.libraryCount }, (_, idx) => ({
              id: `spec-lib-${browsedPile.seatId}-${idx}`,
              object: null,
              faceUp: false,
            }))
          : board[browsedPile.zone].map((obj) => ({
              id: obj.handle,
              object: obj,
              faceUp: obj.identity.kind === "known",
            })),
    };
  }, [browsedPile, snapshot, source.seatNames]);

  const spectatorSnapshot = useMemo(
    () =>
      snapshot
        ? {
            ...snapshot,
            decisions: [],
            turn: snapshot.turn && { ...snapshot.turn, prioritySeatIds: [] },
          }
        : null,
    [snapshot],
  );

  return (
    <>
      <ImmersiveFrame
        inert={Boolean(snapshot) && !tableReady}
        playersLabel="Players"
        trayHeight={dock.trayHeight}
        leading={
          <button
            type="button"
            className={hud.circleHudAction}
            aria-label="Leave spectator view"
            onClick={onBack}
          >
            <ArrowLeft size={ICON} aria-hidden="true" />
          </button>
        }
        trailing={<MatchGlobalTrailing onLeaveTable={onBack} />}
      >
        {spectatorSnapshot && shownView ? (
          <MatchTable
            prints={source.prints}
            snapshot={spectatorSnapshot}
            view={shownView}
            seatNames={source.seatNames}
            seatBadges={source.seatBadges}
            faceOf={source.faceOf}
            clearBottom={dock.clearBottom}
            graphicsQuality={preferences.graphicsQuality}
            cameraAngle={preferences.cameraAngle}
            fastMode={preferences.spikeFastMode}
            roomRequest={roomRequest}
            onRoomFailure={room.onFailure}
            onReadyChange={setTableReady}
            onLoadProgress={handleLoadProgress}
            onCard={(obj) => setInspectedCard(obj)}
            onCardInspect={(obj) => setInspectedCard(obj)}
            onPile={(zone, seatId) => setBrowsedPile({ seatId, zone })}
          />
        ) : (
          <SpectatorConnectingScreen label="Connecting to live spectator stream…" />
        )}
      </ImmersiveFrame>
      {snapshot && (
        <MatchLoadingScreen
          ready={tableReady}
          viewerLoadProgress={loadProgress}
          snapshot={snapshot}
          seatNames={source.seatNames}
          seatBadges={source.seatBadges}
          title={source.title}
          subtitle={
            source.isSingleGame === false || source.gameIndex > 0
              ? `Game ${source.gameIndex + 1} · Preparing table`
              : "Preparing table"
          }
          spectating
        />
      )}
      {overlayModel && tableReady && (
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
        prints={source.prints}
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
        prints={source.prints}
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

/** Mounted only after the server spectator stream window policy has explicitly authorized spectating. */
function AuthorizedConnectedSpectator({
  matchId,
  serverPolicy,
}: {
  matchId: string;
  serverPolicy: SpectatorWindowPolicy;
}): ReactElement {
  const navigate = useNavigate();
  const source = useConnectedSpectator(matchId, serverPolicy);
  if (source.status === "loading") {
    return (
      <SpectatorConnectingScreen label="Connecting to live spectator stream…" />
    );
  }
  if (source.status !== "ready") {
    return (
      <section className={s.empty} aria-label="Spectator unavailable">
        <EmptyState title="Spectator unavailable" />
      </section>
    );
  }
  return (
    <RequiredRoom
      seed={matchId}
      seatCount={source.snapshot?.players.length ?? source.seatNames.size}
      onBack={() => void navigate("/open-play/tables")}
    >
      {(room) => (
        <ReadySpectator
          key={matchId}
          room={room}
          source={source}
          serverPolicy={serverPolicy}
          onBack={() => void navigate("/open-play/tables")}
        />
      )}
    </RequiredRoom>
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
    return <SpectatorConnectingScreen label="Checking spectator access…" />;
  }
  if (!owner || !services) {
    return (
      <section className={s.empty} aria-label="Spectator unavailable">
        <EmptyState title="Sign in to spectate" />
      </section>
    );
  }
  if (streamWindow.isLoading) {
    return (
      <SpectatorConnectingScreen label="Verifying anti-snipe spectator delay…" />
    );
  }
  // Fail closed whenever the server policy cannot be verified or explicitly refuses spectating.
  if (streamWindow.isError || streamWindow.data?.status !== "success") {
    return (
      <section className={s.empty} aria-label="Spectator unavailable">
        <EmptyState title="Spectator unavailable" />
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
  if (!matchId) {
    return (
      <section className={s.empty} aria-label="Spectator unavailable">
        <EmptyState title="Choose a match to spectate" />
      </section>
    );
  }
  return <ConnectedSpectator matchId={matchId} />;
}
