import type { ReactElement } from "react";
import { useNavigate, useParams } from "react-router-dom";
import { DEFAULT_UNBADGED_SEAL_ID } from "@spellwake/rank-emblem/spec";
import { useConnectedIdentity } from "../account/connected-account";
import { lobbyPath } from "../lobby/LobbyRoutes";
import { useConnectedFindMatch } from "../play/connected-find-match";
import { useConnectedQuests } from "../play/connected-quests";
import { useConnectedOnboarding } from "../play/connected-onboarding";
import { DeckBuilderPage } from "../routes/builder/DeckBuilderPage";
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

function AccountPlay({
  mode,
  deck,
  onFriends,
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
          : `${lobbyPath(mode)}?room=${found.roomId}`,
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
      onFriends={onFriends}
      onClose={onClose}
    />
  );
}

function AccountCollectionShelf(): ReactElement {
  const collectionQuests = useConnectedQuests();
  const onboarding = useConnectedOnboarding();
  return (
    <DeckShelfPage
      mode="collection"
      source={useConnectedDeckShelf("collection")}
      play={(props) => <AccountPlay mode="collection" {...props} />}
      quests={collectionQuests}
      welcomeMilestones={
        onboarding.state.status === "ready"
          ? onboarding.state.data.welcomeMilestones
          : null
      }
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
  return <DeckBuilderPage source={useConnectedDeckBuilder(deckId)} />;
}
