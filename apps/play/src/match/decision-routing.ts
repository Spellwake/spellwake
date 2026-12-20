import type { PlayerDomain } from "@spellwake/application-contracts";

/**
 * Each decision needs a complete answer path. Board targeting, opening hands
 * and mana shortcuts may take over when all offered choices are reachable.
 * They must leave the underlying answer path intact when they cannot.
 */
export const decisionOwners = {
  "split-cast": "casting",
  "adventure-cast": "casting",
  "madness-cast": "casting",
  "impulse-cast": "casting",
  "cascade-cast": "casting",
  "rebound-cast": "casting",
  "suspended-cast": "casting",
  attackers: "combat",
  blockers: "combat",
  "combat-damage": "combat",
  options: "choice",
  objects: "choice",
  targets: "choice",
  legend: "choice",
  number: "choice",
  ordering: "workspace",
  "target-list": "workspace",
  "counter-removal": "workspace",
  prevention: "workspace",
  "trigger-modes": "workspace",
  "attack-cost": "workspace",
  "prompt-choice": "workspace",
  distribution: "workspace",
  payment: "workspace",
  "library-search": "workspace",
  "library-top": "workspace",
} as const satisfies Record<PlayerDomain["kind"], "casting" | "combat" | "choice" | "workspace">;

type Owners = typeof decisionOwners;
type KindsFor<T> = { [K in keyof Owners]: Owners[K] extends T ? K : never }[keyof Owners];
type OwnedBy<T> = Extract<PlayerDomain, { kind: KindsFor<T> }>;

export type DedicatedDomain = OwnedBy<"casting" | "combat">;
export type WorkspaceDomain = OwnedBy<"workspace"> |
  (Extract<PlayerDomain, { kind: "objects" }> & { untapConstraints: NonNullable<Extract<PlayerDomain, { kind: "objects" }>["untapConstraints"]> });

export function usesWorkspace(domain: PlayerDomain): domain is WorkspaceDomain {
  return decisionOwners[domain.kind] === "workspace" ||
    (domain.kind === "objects" && domain.untapConstraints !== undefined);
}

export function usesResolutionCasting(domain: PlayerDomain): domain is OwnedBy<"casting"> {
  return decisionOwners[domain.kind] === "casting";
}
