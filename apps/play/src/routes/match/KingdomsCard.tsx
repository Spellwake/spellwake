import { useState } from "react";
import type { PlayerSnapshot } from "@spellwake/application-contracts";
import { ActionButton, Dialog } from "@spellwake/ui";
import { MAGIC_CARD_BACK_URL } from "../../cosmetics/card-backs";
import { scryfallImage } from "../../data/scryfall-images";
import { CompositedTriggerCard, type CompositedTriggerCardSpec } from "./CompositedTriggerCard";
import * as s from "./kingdoms-card.css";

type Role = NonNullable<PlayerSnapshot["players"][number]["kingdomsRole"]>;

const roles = {
  king: {
    name: "King", frameAccent: "gold",
    artUrl: scryfallImage("0e259db1-14db-4314-998c-6a076a28d8cb", "art_crop"), // Kenrith, the Returned King
    goal: "Survive the Bandits, the Assassin and any Usurper. The Knight wins with you.",
  },
  knight: {
    name: "Knight", frameAccent: "W",
    artUrl: scryfallImage("642c6354-4dab-45c9-a1a6-57bd16f16e30", "art_crop"), // Knight of the White Orchid
    goal: "Keep the King alive until every enemy falls. You share the King's victory even if you fall.",
  },
  bandit: {
    name: "Bandit", frameAccent: "R",
    artUrl: scryfallImage("0ecbe097-ba51-42e5-957c-382eb66c08f0", "art_crop"), // Robber of the Rich
    goal: "Both Bandits win when the King falls, unless the Assassin is the last survivor.",
  },
  assassin: {
    name: "Assassin", frameAccent: "B",
    artUrl: scryfallImage("d12e8109-8215-46b5-a0af-fe7e4b6b10b0", "art_crop"), // Royal Assassin
    goal: "Be the last survivor. Keep the King alive until you can defeat everyone else.",
  },
  usurper: {
    name: "Usurper", frameAccent: "U",
    artUrl: scryfallImage("e568fd9d-5800-4eeb-87c6-7c33dc14f81d", "art_crop"), // Marchesa, the Black Rose
    goal: "Deal lethal damage to the King and survive to swap roles. The crown can change hands only once.",
  },
} satisfies Record<Role, Pick<CompositedTriggerCardSpec, "name" | "frameAccent" | "artUrl"> & { goal: string }>;

export function KingdomsCard({
  role, revealed, opening, fast, retired, onClose,
}: {
  role: Role;
  revealed: boolean;
  opening: boolean;
  fast: boolean;
  retired: boolean;
  onClose: () => void;
}) {
  const [faceUp, setFaceUp] = useState(!opening);
  const { goal, ...face } = roles[role];
  const objective = role === "usurper" && revealed && !retired
      ? "The crown has changed hands. You cannot swap again, but you can still win with a card effect."
      : goal;
  return (
    <Dialog open title="Kingdoms" size="compact" onClose={onClose}
      dismissible={!opening}
      actions={opening && (
        <ActionButton onClick={faceUp ? onClose : () => setFaceUp(true)}>
          {faceUp ? "Continue" : "View my role"}
        </ActionButton>
      )}
    >
      <div className={s.stage}>
        <div className={s.card} data-fast={fast} data-revealed={faceUp}>
          <button type="button" className={s.back} disabled={faceUp}
            aria-hidden={faceUp} aria-label="Turn card over" onClick={() => setFaceUp(true)}>
            <img className={s.backImage} alt="" src={MAGIC_CARD_BACK_URL} />
          </button>
          <div className={s.front}>
            {faceUp && (
              <CompositedTriggerCard
                key={role}
                spec={{ ...face, typeLine: "Kingdoms Role", oracleText: objective }}
              />
            )}
          </div>
        </div>
        <span className={s.scope} role="status">
          {!faceUp ? "Turn over your role card" : revealed || retired ? "Visible to everyone" : "Only you can see this"}
        </span>
      </div>
    </Dialog>
  );
}
