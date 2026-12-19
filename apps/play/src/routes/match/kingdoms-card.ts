import { useEffect, useMemo, useState } from "react";
import { inlineStaticAssetUrl, renderCardFrameToPreviewBlob } from "@spellwake/card-renderer";
import type { PlayerSnapshot } from "@spellwake/application-contracts";
import { scryfallImage } from "../../data/scryfall-images";
import { buildFrameInput, type CompositedTriggerCardSpec } from "./CompositedTriggerCard";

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

export function kingdomFace(role: Role, revealed: boolean): CompositedTriggerCardSpec {
  const { goal, ...face } = roles[role];
  const oracleText = role === "usurper" && revealed
    ? "The crown has changed hands. You cannot swap again, but you can still win with a card effect."
    : goal;
  return { ...face, typeLine: "Kingdoms Role", oracleText };
}

// Never put a private role in the shared print cache. Revoke its texture on
// seat changes and ignore late renders from a former seat or a former King.
export function useKingdomFace(player: PlayerSnapshot["players"][number] | undefined) {
  const role = player?.kingdomsRole;
  const revealed = !!player?.kingdomsRevealed;
  const key = role ? [player.seatId, role, revealed].join("/") : undefined;
  const [texture, setTexture] = useState<{ key: string; url: string }>();
  useEffect(() => {
    if (!role || !key) return;
    let active = true;
    let url: string | undefined;
    const input = buildFrameInput(kingdomFace(role, revealed), "kingdom");
    // External resources cannot be loaded by a rasterized SVG image.
    void Promise.all([inlineStaticAssetUrl(input.face.artUrl), inlineStaticAssetUrl(input.setSymbolUrl)])
      .then(([artUrl, setSymbolUrl]) => renderCardFrameToPreviewBlob({
        ...input, face: { ...input.face, artUrl }, setSymbolUrl,
      }, { width: 744 })).then((blob) => {
      if (!active) return;
      url = URL.createObjectURL(blob);
      setTexture({ key, url });
    }).catch(() => { /* The table renders the same name and rules without art. */ });
    return () => {
      active = false;
      if (url) URL.revokeObjectURL(url);
    };
  }, [key, role, revealed]);
  return useMemo(() => role
    ? { ...kingdomFace(role, revealed), url: texture?.key === key ? texture?.url : undefined }
    : undefined, [role, revealed, texture, key]);
}

export type KingdomFace = ReturnType<typeof useKingdomFace>;
