import { z } from "zod";
import { scryfallImage, toArtCropUrl } from "../../data/scryfall-images";
import {
  normalizeCardBorderColor,
  resolveEventCardBackUrl,
  resolveEventCardFinish,
} from "./event-card-inspection";
import type { EventCard, LimitedColor } from "./event-types";
import type { TableParticipantPreview } from "./tables-types";

// Both registration RPCs accept two decimal digits per added land.
export const MAX_BASIC_COPIES = 99;

export function canAddBasic(destination: string, betweenRounds: boolean) {
  return destination === "main" || (betweenRounds && destination === "sideboard");
}

export function viewerSubmittedDeck(
  participants: readonly Pick<TableParticipantPreview, "accountId" | "isSelf" | "deckSubmitted">[],
  accountId: string | undefined,
) {
  return Boolean(accountId && participants.some((seat) =>
    seat.deckSubmitted && (seat.accountId ? seat.accountId === accountId : seat.isSelf),
  ));
}

const optionalStringList = z.array(z.string()).nullish();

const card = z.object({
  id: z.string().uuid(),
  name: z.string(),
  backName: z.string().nullish(),
  back_name: z.string().nullish(),
  quantity: z.number().int().min(1).max(99),
  colors: z.array(z.string()),
  manaCost: z.string(),
  manaValue: z.number(),
  typeLine: z.string(),
  oracleText: z.string().nullish(),
  oracle_text: z.string().nullish(),
  rarity: z.string(),
  flavorName: z.string().nullish(),
  flavor_name: z.string().nullish(),
  faceUrl: z.string().nullish(),
  backUrl: z.string().nullish(),
  back_url: z.string().nullish(),
  backImageRef: z.string().nullish(),
  back_image_ref: z.string().nullish(),
  externalPrintingRef: z.string().nullish(),
  external_printing_ref: z.string().nullish(),
  finish: z.string().nullish(),
  setCode: z.string().nullish(),
  set_code: z.string().nullish(),
  collectorNumber: z.string().nullish(),
  collector_number: z.string().nullish(),
  layout: z.string().nullish(),
  promoTypes: optionalStringList,
  promo_types: optionalStringList,
  frameEffects: optionalStringList,
  frame_effects: optionalStringList,
  borderColor: z.string().nullish(),
  border_color: z.string().nullish(),
  fullArt: z.boolean().nullish(),
  full_art: z.boolean().nullish(),
  squareCorners: z.boolean().nullish(),
  square_corners: z.boolean().nullish(),
  serialNumber: z.string().nullish(),
  serial_number: z.string().nullish(),
});

function nonEmptyList(
  primary: readonly string[] | null | undefined,
  fallback: readonly string[] | null | undefined,
): readonly string[] | null {
  const source = primary ?? fallback;
  if (!source) return null;
  const filtered = source.filter((item) => item.trim().length > 0);
  return filtered.length > 0 ? filtered : null;
}

function copies(row: z.infer<typeof card>): EventCard[] {
  const mono = row.colors[0] ?? "";
  const color: LimitedColor = row.typeLine.includes("Land") ? "L"
    : row.colors.length > 1 ? "M"
    : /^[WUBRG]$/.test(mono) ? mono as LimitedColor : "C";
  const rarity = row.rarity;
  const externalPrintingRef =
    row.externalPrintingRef ?? row.external_printing_ref ?? null;
  const faceUrl =
    row.faceUrl ??
    (externalPrintingRef ? scryfallImage(externalPrintingRef, "normal") : null);
  const artUrl = faceUrl ? (toArtCropUrl(faceUrl) ?? faceUrl) : null;
  const layout = row.layout ?? null;
  const rawBackUrl =
    row.backUrl ?? row.back_url ?? row.backImageRef ?? row.back_image_ref ?? null;
  const backUrl = resolveEventCardBackUrl({
    backUrl: rawBackUrl,
    externalPrintingRef,
    layout,
    faceUrl,
  });
  const promoTypes = nonEmptyList(row.promoTypes, row.promo_types);
  const frameEffects = nonEmptyList(row.frameEffects, row.frame_effects);
  const borderColor = normalizeCardBorderColor(
    row.borderColor ?? row.border_color,
  );
  const fullArt = Boolean(row.fullArt ?? row.full_art);
  const squareCorners = Boolean(row.squareCorners ?? row.square_corners);
  const finish = resolveEventCardFinish({
    finish: row.finish ?? null,
    promoTypes,
    frameEffects,
    borderColor,
    fullArt,
  });
  const setCode = (row.setCode ?? row.set_code)?.trim().toUpperCase() || null;
  const collectorNumber = row.collectorNumber ?? row.collector_number ?? null;
  const serialNumber = row.serialNumber ?? row.serial_number ?? null;
  const flavorName = row.flavorName ?? row.flavor_name ?? null;
  const backName = row.backName ?? row.back_name ?? null;
  const oracleText = row.oracleText ?? row.oracle_text ?? "";

  return Array.from({ length: row.quantity }, (_, i) => ({
    id: i ? row.id + "/" + i : row.id,
    name: row.name,
    ...(backName ? { backName } : {}),
    cost: Array.from(row.manaCost.matchAll(/\{([^}]+)\}/g), (m) => m[1]!),
    manaValue: row.manaValue,
    color,
    typeLine: row.typeLine,
    oracleText,
    rarity: rarity === "rare" || rarity === "mythic" || rarity === "uncommon" ? rarity : "common",
    ...(flavorName ? { flavorName } : {}),
    ...(finish ? { finish } : {}),
    ...(setCode ? { setCode } : {}),
    ...(collectorNumber ? { collectorNumber } : {}),
    ...(layout ? { layout } : {}),
    ...(promoTypes ? { promoTypes } : {}),
    ...(frameEffects ? { frameEffects } : {}),
    ...(borderColor ? { borderColor } : {}),
    ...(fullArt ? { fullArt: true } : {}),
    ...(squareCorners ? { squareCorners: true } : {}),
    ...(serialNumber ? { serialNumber } : {}),
    faceUrl,
    ...(backUrl ? { backUrl } : {}),
    artUrl,
  }));
}

const seatView = z.object({
  packId: z.string().uuid().nullable(),
  packNumber: z.number().nullable(),
  packCount: z.number().int().positive().nullish(),
  pickNumber: z.number().nullable(),
  picksRequired: z.number().int().min(0).max(2).optional(),
  burnRequired: z.boolean().default(false),
  pack: z.array(card).transform((rows) => rows.flatMap(copies)),
  pool: z.array(card).transform((rows) => rows.flatMap(copies)),
  label: z.string(),
}).transform((view) => ({
  ...view,
  // A deployment can still have a cached ordinary one-pick response.
  picksRequired: view.picksRequired ?? Math.min(1, view.pack.length),
}));

export function phantomSeatView(value: unknown) {
  return seatView.safeParse(value).data;
}

type Pack = Pick<z.infer<typeof seatView>, "pack" | "picksRequired" | "burnRequired">;
export type DraftSelection = { itemIds: string[]; burnItemId?: string };

export function chooseDraftCard(
  pack: Pack,
  selection: DraftSelection,
  id: string,
  markBurn = false,
): DraftSelection {
  if (!pack.picksRequired || !pack.pack.some((c) => c.id === id)) return selection;
  const { itemIds, burnItemId } = selection;
  if (burnItemId === id) return { itemIds };
  if (markBurn && pack.burnRequired) {
    return { itemIds: itemIds.filter((pick) => pick !== id), burnItemId: id };
  }
  if (itemIds.includes(id)) {
    return { ...selection, itemIds: itemIds.filter((pick) => pick !== id) };
  }
  if (itemIds.length === pack.picksRequired && pack.burnRequired) {
    return { itemIds, burnItemId: id };
  }
  return { ...selection, itemIds: [...itemIds, id].slice(-pack.picksRequired) };
}

export function completeDraftPick(pack: Pack, { itemIds, burnItemId }: DraftSelection): boolean {
  if (!pack.picksRequired || itemIds.length !== pack.picksRequired ||
      pack.burnRequired !== Boolean(burnItemId)) return false;
  const selected = burnItemId ? [...itemIds, burnItemId] : itemIds;
  return new Set(selected).size === selected.length &&
    selected.every((id) => pack.pack.some((c) => c.id === id));
}

// History can preserve sideboard preferences, never the cards or proof of ownership.
export function partitionLimitedPool(pool: EventCard[], state: unknown) {
  const ids = z.object({ draftSideIds: z.array(z.string()) }).safeParse(state).data?.draftSideIds;
  const side = new Set(ids);
  return {
    mainboard: pool.filter((c) => !side.has(c.id)),
    sideboard: pool.filter((c) => side.has(c.id)),
  };
}
