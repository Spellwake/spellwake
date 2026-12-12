import { Suspense, lazy, type ReactElement } from "react";
import { useNavigate, useParams } from "react-router-dom";
import { DEFAULT_UNBADGED_SEAL_ID } from "@spellwake/rank-emblem/spec";
import { useConnectedIdentity } from "../account/connected-account";
import { EmblemLoader } from "../components/shell/EmblemLoader";
import { useConnectedFindMatch } from "../play/connected-find-match";
import { useConnectedQuests } from "../play/connected-quests";
import { routeLoaders } from "../routes/route-preload";
import {
  DeckShelfPage,
  type PlayProps,
} from "../routes/collection/DeckShelfPage";
import { PlayDialog } from "../routes/collection/PlayDialog";
import {
  useConnectedDeckBuilder,
  useConnectedDeckShelf,
} from "./connected-sources";
import type { PlayMode } from "./deck-sources";

const LazyDeckBuilderPage = lazy(() =>
  routeLoaders.deckBuilder().then((m) => ({ default: m.DeckBuilderPage })),
);

const lobbyPathForMode = (mode: PlayMode): string =>
  mode === "open" ? "/open-play/lobby" : "/collection/lobby";

function AccountPlay({
  mode,
  deck,
  onCreateTable,
  onClose,
}: PlayProps & { mode: PlayMode }): ReactElement {
  const navigate = useNavigate();
  const identity = useConnectedIdentity();
  const find = useConnectedFindMatch(
    mode,
    deck,
    (found) =>
      // A seat that could not be readied is shown its room, where it can be.
      void navigate(
        found.to === "table"
          ? `/match?room=${found.roomId}`
          : `${lobbyPathForMode(mode)}?room=${found.roomId}`,
      ),
  );
  return (
    <PlayDialog
      deck={deck}
      mode={mode}
      find={find}
      player={{
        portrait: identity.portrait,
        equippedSealId: identity.sealId,
        formatRankSealId:
          identity.formatRankSeals?.[deck.format.toLowerCase()] ??
          DEFAULT_UNBADGED_SEAL_ID,
      }}
      onCreateTable={onCreateTable}
      onClose={onClose}
    />
  );
}

function AccountCollectionShelf(): ReactElement {
  const collectionQuests = useConnectedQuests();
  return (
    <DeckShelfPage
      mode="collection"
      source={useConnectedDeckShelf("collection")}
      play={(props) => <AccountPlay mode="collection" {...props} />}
      quests={collectionQuests}
    />
  );
}

function AccountOpenShelf(): ReactElement {
  return (
    <DeckShelfPage
      mode="open"
      source={useConnectedDeckShelf("open")}
      play={(props) => <AccountPlay mode="open" {...props} />}
    />
  );
}

export function DeckShelfRoute({ mode }: { mode: PlayMode }): ReactElement {
  return mode === "collection" ? (
    <AccountCollectionShelf />
  ) : (
    <AccountOpenShelf />
  );
}

export function DeckBuilderRoute(): ReactElement {
  const { deckId } = useParams();
  return (
    <Suspense
      fallback={
        <div
          style={{
            flex: 1,
            minHeight: 0,
            display: "flex",
            alignItems: "center",
            justifyContent: "center",
          }}
        >
          <EmblemLoader label="Loading deck builder" />
        </div>
      }
    >
      <LazyDeckBuilderPage source={useConnectedDeckBuilder(deckId)} />
    </Suspense>
  );
}
