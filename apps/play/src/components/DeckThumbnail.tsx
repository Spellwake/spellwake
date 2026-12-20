import {
  DeckBoxStill,
  DEFAULT_APPEARANCE,
  type BoxAppearance,
} from "@spellwake/deck-box";
import { DECK_BOX_MODEL_URL } from "../lib/deck-box-model";

export function DeckThumbnail({
  deck,
  className,
}: {
  deck: { appearance?: BoxAppearance; showcaseArtUrl?: string | null };
  className: string;
}) {
  return (
    <DeckBoxStill
      className={className}
      appearance={
        deck.appearance ?? {
          ...DEFAULT_APPEARANCE,
          faceArt: deck.showcaseArtUrl ?? null,
        }
      }
      modelUrl={DECK_BOX_MODEL_URL}
      artworkUrl={import.meta.env.BASE_URL}
    />
  );
}
