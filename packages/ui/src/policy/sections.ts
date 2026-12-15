// Kept separate so the app can open the first document without loading the dialog up front.
export const POLICY_SECTIONS = ["agreement", "privacy", "terms"] as const;
export type PolicySection = (typeof POLICY_SECTIONS)[number];
export const DEFAULT_POLICY_SECTION = POLICY_SECTIONS[0];
