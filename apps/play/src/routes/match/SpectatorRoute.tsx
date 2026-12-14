import type { ReactElement } from "react";
import { useNavigate, useParams } from "react-router-dom";
import { useQuery } from "@tanstack/react-query";
import { ActionButton, EmptyState } from "@spellwake/ui";
import { useAccount } from "../../auth/AccountProvider";
import { ownerBearer } from "../../data/account";
import { SpellwakeLogo } from "../../components/shell/SpellwakeLogo";
import { useConnectedSpectator } from "../../match/connected-spectator";
import type { SpectatorWindowPolicy } from "../../match/spectator-overlay";
import { RequiredRoom } from "./RequiredRoom";
import { FireflySwarmCanvas } from "./FireflySwarmCanvas";
import { WatchGame, type ViewingSource } from "./WatchGame";
import * as loadingStyles from "./match-loading.css";
import * as s from "./replay.css";

function SpectatorConnectingScreen({
  label,
  onBack,
}: {
  label: string;
  onBack?: () => void;
}): ReactElement {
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
            <SpellwakeLogo
              active
              mode="loader"
              className={loadingStyles.logo}
            />
          </div>
          <p className={loadingStyles.subtitle}>{label}</p>
          {onBack && <ActionButton onClick={onBack}>Back</ActionButton>}
        </header>
      </div>
    </div>
  );
}

function ReadySpectator({
  source,
  room,
  serverPolicy,
  onBack,
}: {
  source: ViewingSource;
  room: import("./RequiredRoom").TableRoom;
  serverPolicy: SpectatorWindowPolicy;
  onBack: () => void;
}): ReactElement {
  if (!source.snapshot)
    return <SpectatorConnectingScreen label="Connecting to the table…" />;
  return (
    <WatchGame
      key={source.games[source.gameIndex]?.id}
      mode={{ kind: "spectator", policy: serverPolicy }}
      source={source}
      room={room}
      snapshot={source.snapshot}
      onBack={onBack}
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
  const source = useConnectedSpectator(matchId, serverPolicy);
  if (source.status === "loading") {
    return (
      <SpectatorConnectingScreen
        label={
          serverPolicy.delaySeconds > 0
            ? "Waiting for delayed broadcast..."
            : "Connecting to the table..."
        }
        onBack={() => void navigate("/open-play/tables")}
      />
    );
  }
  if (source.status !== "ready") {
    return (
      <section className={s.empty} aria-label="Spectator unavailable">
        <EmptyState
          title="Spectator unavailable"
          action={
            <ActionButton onClick={() => void navigate("/open-play/tables")}>
              Back
            </ActionButton>
          }
        />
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
  const navigate = useNavigate();
  const { state, services } = useAccount();
  const owner =
    state.status === "ready" && state.session.accountId
      ? { ...state.session, accountId: state.session.accountId }
      : null;

  const streamWindow = useQuery({
    refetchInterval: 15_000,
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
        <EmptyState
          title="Spectator unavailable"
          action={
            <ActionButton onClick={() => void navigate("/open-play/tables")}>
              Back
            </ActionButton>
          }
        />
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
      key={JSON.stringify([owner.accountId, matchId, serverPolicy])}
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
