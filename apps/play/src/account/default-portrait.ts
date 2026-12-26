import { useMemo } from "react";
import { scryfallImage } from "../data/scryfall-images";
import type { Portrait } from "./account-sources";
import { CENTRED } from "./portrait-crop";

/**
 * Curated pool of 48 verified, high-resolution, non-Universes-Beyond paper
 * Magic: The Gathering Scryfall printing UUIDs used for deterministic default
 * player portraits when `app.profile.printing_id` is `NULL`.
 */
export const CURATED_DEFAULT_PORTRAIT_PRINTINGS = [
  "c8817585-0d32-4d56-9142-0d29512e86a9", // Jace, the Mind Sculptor
  "efbb7256-9337-4183-8bda-a419f3f2c501", // Liliana of the Veil
  "40cb22c8-cb03-45c9-bb0e-b8cabdcc43cd", // Chandra, Torch of Defiance
  "08cf7ee6-ba30-42cd-a5b3-fd2fe7252f11", // Garruk Wildspeaker
  "2d911053-a026-4b20-ba2d-dbcc367c1413", // Ajani Goldmane
  "746d56ef-7ac5-403b-bca3-1cd267de97df", // Elspeth, Knight-Errant
  "5d10b752-d9cb-419d-a5c4-d4ee1acb655e", // Teferi, Hero of Dominaria
  "f857bbe4-5619-4733-a0c7-69700f2ef4f3", // Nissa, Who Shakes the World
  "ab98caf7-cc24-4027-ad8a-026150b61858", // Sorin, Lord of Innistrad
  "9e80f2fc-06d4-4ce9-b23b-3e4af1208fa5", // Nicol Bolas, Planeswalker
  "9c017fa9-7021-417a-9c2e-3df409644fcf", // Ugin, the Spirit Dragon
  "4b0c6662-4dde-40a2-97e0-0318478c0367", // Karn Liberated
  "d0d33d52-3d28-4635-b985-51e126289259", // Atraxa, Praetors' Voice
  "7b7a348a-51f7-4dc5-8fe7-1c70fea5e050", // Urza, Lord High Artificer
  "b5a79f5d-d0df-4799-ac3a-84305e3af0c9", // Yawgmoth, Thran Physician
  "824b2d73-2151-4e5e-9f05-8f63e2bdcaa9", // Krenko, Mob Boss
  "317f1133-7cf8-4b7a-919e-88c45f8c2c3a", // Avacyn, Angel of Hope
  "4069e510-f3f3-4668-9f13-3546fa9bc7c3", // Griselbrand
  "249db4d4-2542-47ee-a216-e13ffbc2319c", // Emrakul, the Aeons Torn
  "d27cf7b7-7982-46bd-a559-7789c0e74bae", // Kozilek, Butcher of Truth
  "9464a820-65de-44f2-9895-46a35e8621a0", // Ulamog, the Infinite Gyre
  "18adbda4-8d36-47cd-afbc-c785aaa8ed80", // Blightsteel Colossus
  "b8c5e74c-96e7-4a1f-93b7-14d776fe4b2d", // Serra Angel
  "702c4781-670b-49ae-b511-90ed119841b0", // Shivan Dragon
  "8daccbbb-6600-4467-810f-277f01a11771", // Vampire Nocturnus
  "de652420-eacf-4f9d-9f13-c6bc02b0fa72", // Sengir Vampire
  "8aabc541-ff2a-416f-a973-44eda8ec4706", // Squee, Goblin Nabob
  "a2ff0ee3-9600-4c7d-acec-6ec90595384e", // Kiki-Jiki, Mirror Breaker
  "22b36ad5-bf4d-436a-9c3c-fa4acd0052fe", // Snapcaster Mage
  "2520ab23-a068-4462-b261-2754409b4108", // Dark Confidant
  "8be5ee47-8f8a-4e3c-b1a1-9ca0e1fdec7f", // Tarmogoyf
  "4d3473d0-b46f-41f5-ac1e-ba217f7747d4", // Stoneforge Mystic
  "6904ea20-e504-47da-95a0-08739fdde260", // Delver of Secrets
  "c0d74ecd-a595-4012-81b4-083264b40c94", // Young Pyromancer
  "d6bfa227-4309-40ed-952c-279595eab17e", // Monastery Swiftspear
  "cfdb1c47-14be-491f-88b3-bed03489dbc5", // Deathrite Shaman
  "bc6ffc1c-575b-4116-83c9-d13b29886c35", // Aurelia, the Warleader
  "86c5c337-d25f-4c3e-9762-09ed0c2d36d7", // Niv-Mizzet, Parun
  "508b1442-bf2c-4ad6-9bcf-bd894e081ab6", // Meren of Clan Nel Toth
  "705b4d97-2f50-47f7-9053-d748f4337553", // Muldrotha, the Gravetide
  "607c1793-8e5a-4ebf-87c6-7f9c99bbd29a", // Korvold, Fae-Cursed King
  "a577ba08-0aa8-45be-aa83-d5078770127c", // Edgar Markov
  "e71c8c39-3fbb-4a42-9cf6-b3224f5a56fc", // Kaalia of the Vast
  "8bf3929c-957f-4ea2-a27d-7d53979844af", // Breya, Etherium Shaper
  "10d42b35-844f-4a64-9981-c6118d45e826", // The Ur-Dragon
  "bc4a65de-23b5-48f0-b8b7-94608eaced3e", // Gishath, Sun's Avatar
  "8d4e5480-a287-4a25-b855-a26dae555b1c", // Lathril, Blade of the Elves
  "fe9be3e0-076c-4703-9750-2a6b0a178bc9", // Yuriko, the Tiger's Shadow
] as const;

function fnv1a32(input: string): number {
  let hash = 0x811c9dc5;
  for (let i = 0; i < input.length; i += 1) {
    hash ^= input.charCodeAt(i);
    hash = Math.imul(hash, 0x01000193);
  }
  return hash >>> 0;
}

/**
 * Deterministically picks one curated MTG portrait artwork for a player or seat
 * seed (`accountId`, `seatId`, or `username`). Pure and synchronous so every
 * surface renders the same identity for an uncustomized player with zero extra
 * Scryfall API requests.
 */
export function defaultPortraitForSeed(
  seed: string | null | undefined,
): Portrait {
  const normalized = seed?.trim().toLowerCase() || "planeswalker";
  const index =
    fnv1a32(normalized) % CURATED_DEFAULT_PORTRAIT_PRINTINGS.length;
  const printingId = CURATED_DEFAULT_PORTRAIT_PRINTINGS[index]!;
  return {
    artUrl: scryfallImage(printingId, "art_crop")!,
    crop: CENTRED,
  };
}

/**
 * Provides a deterministic curated Magic: The Gathering card artwork as a
 * default profile portrait when a player has not chosen custom artwork yet.
 */
export function useDefaultPortraitArt(
  enabled: boolean,
  seed?: string | null,
): Portrait | null {
  return useMemo(
    () => (enabled ? defaultPortraitForSeed(seed) : null),
    [enabled, seed],
  );
}
