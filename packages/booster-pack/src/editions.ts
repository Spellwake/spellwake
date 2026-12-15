import type { PackTier } from "./pack-print";
export interface PrintEdition {
  form: number;
  variant: string;
  tier: string;
  title: string;
  code: string;
  icon: string;
  art: string;
  alt: string;
  artist: string;
  credit: string;
  faces: string[];
  names: string[];
  sku: {
    label: string;
    quantity: number;
    packName: string;
    cardCount: number | null;
    packCards: number | null;
    decks: string[];
    setName: string;
    hasSampler: boolean;
  };
}
let catalogue: Promise<PrintEdition[]> | undefined;
export function resolveAssetUrl(path: string) {
  const base =
    (import.meta as { env?: { BASE_URL?: string } }).env?.BASE_URL ?? "/";
  return `${base.replace(/\/$/, "")}/${path.replace(/^\//, "")}?press=1`;
}
export function matchEdition(
  records: PrintEdition[],
  form: number,
  code: string,
  label: string,
  tier?: PackTier,
) {
  const set = code.toLowerCase();
  const product = label.toLowerCase();
  return records.find(
    (e) =>
      e.form === form &&
      (e.code === set ||
        (form === 6 && set === "blb" && e.code === "blc") ||
        (form === 10 && set === "ltr" && e.code === "ltc")) &&
      (!e.variant || product.includes(e.variant.toLowerCase())) &&
      (!e.tier || e.tier === tier) &&
      !(form === 3 && tier && tier !== "play") &&
      !(form === 0 && /promo|sample|micro|tournament/i.test(label)),
  );
}
export async function printEdition(
  form: number,
  code: string,
  label: string,
  tier?: PackTier,
) {
  catalogue ??= fetch(resolveAssetUrl("/models/sealed/editions.json"))
    .then((r) => {
      if (!r.ok) throw Error("Sealed print catalogue unavailable");
      return r.json() as Promise<PrintEdition[]>;
    })
    .catch((error) => {
      catalogue = undefined;
      throw error;
    });
  return matchEdition(await catalogue, form, code, label, tier);
}
