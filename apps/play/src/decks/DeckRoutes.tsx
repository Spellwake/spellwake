import { Suspense, lazy, type ReactElement } from "react";
import { useNavigate, useParams } from "react-router-dom";
import { DEFAULT_UNBADGED_SEAL_ID } from "@spellwake/rank-emblem/spec";
import { useSetAtom } from "jotai";
import { useAccount } from "../auth/AccountProvider";
import { tableIntro } from "../match/table-intro";
import { LENGTH_LABEL } from "../play/find-match";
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
import { useRankedMotion } from "../routes/collection/ranked-motion";
import {
  useConnectedDeckBuilder,
  useConnectedDeckShelf,
} from "./connected-sources";
import type { PlayMode } from "./deck-sources";

const LazyDeckBuilderPage = lazy(() =>
  routeLoaders.deckBuilder().then((m) => ({ default: m.DeckBuilderPage })),
);

function CollectionPlay({
  deck,
  onCreateTable,
  onClose,
}: PlayProps): ReactElement {
  const navigate = useNavigate();
  const identity = useConnectedIdentity();
  const { state } = useAccount();
  const setIntro = useSetAtom(tableIntro);
  const motion = useRankedMotion();
  const find = useConnectedFindMatch(
    "collection",
    deck,
    (found) => {
      if (found.to === "table" && state.status === "ready" && state.session.accountId) {
        const active = find.recoveredDeck ?? (find.terms ? deck : null);
        setIntro({
          mode: "ranked",
          roomId: found.roomId,
          accountId: state.session.accountId,
          length: find.searchingLength ? LENGTH_LABEL[find.searchingLength] : null,
          badge: { portrait: identity.portrait, sealId },
          deck: active ? {
            name: active.name,
            appearance: active.appearance,
            format: find.recoveredDeck?.format.name ?? deck.format,
          } : null,
        });
      }
      // A seat that could not be readied is shown its room, where it can be.
      void navigate(
        found.to === "table"
          ? `/match?room=${found.roomId}`
          : `/collection/lobby?room=${found.roomId}`,
        { viewTransition: motion && found.to === "table" },
      );
    },
  );
  const format = find.recoveredDeck?.format;
  const sealId =
    identity.formatRankSeals?.[format?.id ?? deck.formatId] ??
    identity.formatRankSeals?.[(format?.name ?? deck.format).toLowerCase()] ??
    DEFAULT_UNBADGED_SEAL_ID;
  return (
    <PlayDialog
      deck={deck}
      find={find}
      player={{ portrait: identity.portrait, formatRankSealId: sealId }}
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
      play={(props) => <CollectionPlay {...props} />}
      quests={collectionQuests}
    />
  );
}

function AccountOpenShelf(): ReactElement {
  return <DeckShelfPage mode="open" source={useConnectedDeckShelf("open")} />;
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
