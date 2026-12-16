import type { FoilFinishId } from "@spellwake/booster-pack";

export type HandCondition = "nm" | "lp" | "mp" | "unplayable";

// Ordered from the front of the hand to the back, like the deck after it gathers.
export const openingHand = [
  {
    name: "Brainstorm",
    set: "mmq",
    printing: "9ff71d13-c4b7-4125-ab10-db4abbb7a074",
    finish: "traditional",
    condition: "nm",
  },
  {
    name: "Bitterblossom",
    set: "mor",
    printing: "8145fed6-6b51-420a-84cf-4ea5e0aa1883",
    finish: "nonfoil",
    condition: "lp",
  },
  {
    name: "Force of Will",
    set: "ema",
    printing: "ebc01ab4-d89a-4d25-bf54-6aed33772f4b",
    finish: "traditional",
    condition: "nm",
  },
  {
    name: "Liliana of the Veil",
    set: "isd",
    printing: "ac506c17-adc8-49c6-9d8d-43db7cb1ec9d",
    finish: "nonfoil",
    condition: "nm",
  },
  {
    name: "Llanowar Elves",
    set: "m11",
    printing: "c4d1835a-913f-4979-953b-ddd933214538",
    finish: "nonfoil",
    condition: "mp",
  },
  {
    name: "Wasteland",
    set: "tmp",
    printing: "99ff731b-8399-40c8-b539-ba6ba5783771",
    finish: "nonfoil",
    condition: "unplayable",
  },
  {
    name: "Polluted Delta",
    set: "ons",
    printing: "0f7585c8-9e21-4eef-afc1-2852de23db2f",
    finish: "nonfoil",
    condition: "lp",
  },
] as const satisfies readonly {
  name: string;
  set: string;
  printing: string;
  finish: FoilFinishId;
  condition: HandCondition;
}[];

export const deckSleeve = "default-sleeve-midnight-solid-matte";
