import { useEffect, useMemo, useState } from "react";
import { inlineStaticAssetUrl, renderCardFrameToPreviewBlob } from "@spellwake/card-renderer";
import type { PlayerSnapshot } from "@spellwake/application-contracts";
import { participantRole } from "../../match/kingdoms";
import { scryfallImage } from "../../data/scryfall-images";
import { buildFrameInput, type CompositedTriggerCardSpec } from "./CompositedTriggerCard";

type Role = NonNullable<PlayerSnapshot["players"][number]["kingdomsRole"]>;

const roles = {
  king: {
    name: "King", frameAccent: "gold",
    artist: "Kieran Yanner",
    artUrl: scryfallImage("0e259db1-14db-4314-998c-6a076a28d8cb", "art_crop"), // Kenrith, the Returned King
    goal: "Outlive both Bandits, the Assassin, and the Usurper, if present. The Knight wins with you.",
  },
  knight: {
    name: "Knight", frameAccent: "W",
    artist: "Mark Zug",
    artUrl: scryfallImage("642c6354-4dab-45c9-a1a6-57bd16f16e30", "art_crop"), // Knight of the White Orchid
    goal: "Keep the King alive until all enemies fall. You share the King's victory even if you fall.",
  },
  bandit: {
    name: "Bandit", frameAccent: "R",
    artist: "Paul Scott Canavan",
    artUrl: scryfallImage("0ecbe097-ba51-42e5-957c-382eb66c08f0", "art_crop"), // Robber of the Rich
    goal: "Both Bandits win when the King falls, unless the Assassin is the last survivor.",
  },
  assassin: {
    name: "Assassin", frameAccent: "B",
    artist: "Mark Zug",
    artUrl: scryfallImage("d12e8109-8215-46b5-a0af-fe7e4b6b10b0", "art_crop"), // Royal Assassin
    goal: "Be the last player standing when the King falls.",
  },
  usurper: {
    name: "Usurper", frameAccent: "U",
    artist: "Matt Stewart",
    artUrl: scryfallImage("e568fd9d-5800-4eeb-87c6-7c33dc14f81d", "art_crop"), // Marchesa, the Black Rose
    goal: "If you deal lethal damage to the King and survive, you and the King switch roles. This can happen only once.",
  },
} satisfies Record<Role, Pick<CompositedTriggerCardSpec, "name" | "frameAccent" | "artUrl"> & { artist: string; goal: string }>;

function roleFace(role: Role, revealed: boolean, formatted: boolean): CompositedTriggerCardSpec {
  const { goal, ...face } = roles[role];
  const word = role === "usurper" ? "Swap" : "Win";
  const text = role === "usurper" && revealed
    ? "The crown can change hands only once. After the swap, the former King can still win with a card effect."
    : goal;
  return { ...face, typeLine: "Kingdoms Role", oracleText: `${formatted ? `*${word}*` : word} — ${text}` };
}

// Keep formatting markers out of screen-reader labels and text-only fallbacks.
export function kingdomFace(role: Role, revealed: boolean) {
  return roleFace(role, revealed, false);
}

export function kingdomFrameInput(role: Role, revealed: boolean) {
  return buildFrameInput(roleFace(role, revealed, true), "kingdom");
}

// Never put a private role in the shared print cache. Revoke its texture on
// seat changes and ignore late renders from a former seat or a former King.
export function useKingdomFace(snapshot: PlayerSnapshot, spectating: boolean) {
  const player = participantRole(snapshot, spectating);
  const role = player?.role;
  const revealed = player?.revealed ?? false;
  const key = player ? [snapshot.basis.gameId, player.seatId, role, revealed].join("/") : undefined;
  const [texture, setTexture] = useState<{ key: string; url: string }>();
  useEffect(() => {
    if (!role || !key) return;
    let active = true;
    let url: string | undefined;
    const input = kingdomFrameInput(role, revealed);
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
