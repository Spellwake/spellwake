import { useEffect, type ReactElement } from "react";
import { motion, useReducedMotion } from "motion/react";
import type { PlayerObject } from "@spellwake/application-contracts";
import { visiblePrint, type MatchPrints } from "../../match/match-prints";
import { MatchCardFace } from "./MatchCardFace";
import {
  isActivatableAbility,
  type SpecialActionItem,
} from "../../match/action-wiring";
import * as sheet from "./action-sheet.css";
import * as s from "./card-overlays.css";

function cardLabel(object: PlayerObject): string {
  return object.identity.kind === "known"
    ? object.identity.characteristics.name
    : "Face-down card";
}

/**
 * Direct up-in-your-face card inspection (S1-07 Rev 2):
 * Lifts the physical card face straight toward the viewer with zero duplicate
 * text side-panel, highlighting activatable abilities directly inside the
 * card's printed rules-text box.
 */
export function CardInspectOverlay({
  object,
  prints,
  artUrl,
  hasPriority,
  canActivateAbilities = true,
  commandPending,
  canCastOrPlay = false,
  castOrPlayLabel = "Cast",
  onCastOrPlay,
  specialActions = [],
  onSpecialAction,
  onActivateAbility,
  onClose,
}: {
  object: PlayerObject | null;
  prints: MatchPrints;
  artUrl: string | undefined;
  hasPriority: boolean;
  canActivateAbilities?: boolean;
  commandPending: boolean;
  canCastOrPlay?: boolean;
  castOrPlayLabel?: string;
  onCastOrPlay?: ((object: PlayerObject) => void) | undefined;
  specialActions?: readonly SpecialActionItem[];
  onSpecialAction?:
    | ((object: PlayerObject, action: SpecialActionItem) => void)
    | undefined;
  onActivateAbility: (
    object: PlayerObject,
    ability: PlayerObject["abilities"][number],
  ) => void;
  onClose: () => void;
}): ReactElement | null {
  const reduced = useReducedMotion();

  useEffect(() => {
    if (!object) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.stopPropagation();
      onClose();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [object, onClose]);

  if (!object) return null;

  const title = cardLabel(object);
  const activatableAbilities = object.abilities.filter(isActivatableAbility);
  const showAbilities =
    hasPriority && canActivateAbilities && activatableAbilities.length > 0;
  const showCastOrPlay = hasPriority && canCastOrPlay && Boolean(onCastOrPlay);
  const showSpecialActions =
    hasPriority && specialActions.length > 0 && Boolean(onSpecialAction);

  return (
    <div
      className={s.inspectBackdrop}
      role="dialog"
      aria-modal="true"
      aria-label={title}
      onClick={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
      onContextMenu={(event) => {
        event.preventDefault();
        onClose();
      }}
    >
      <motion.div
        className={s.inspectCardFrame}
        initial={reduced ? false : { opacity: 0, scale: 0.9, y: 18 }}
        animate={{ opacity: 1, scale: 1, y: 0 }}
        transition={{ duration: reduced ? 0 : 0.2, ease: [0.22, 1, 0.36, 1] }}
      >
        {artUrl ? (
          <MatchCardFace
            url={artUrl}
            name={title}
            print={visiblePrint(prints, object)}
            className={s.inspectCardImg}
            inspecting
          />
        ) : (
          <div className={s.inspectFallbackFace}>
            <div className={s.inspectFallbackHeader}>
              <span>{title}</span>
              {object.identity.kind === "known" &&
                object.identity.characteristics.manaCost && (
                  <span>{object.identity.characteristics.manaCost}</span>
                )}
            </div>
            {object.identity.kind === "known" && (
              <>
                <span className={s.inspectFallbackType}>
                  {object.identity.characteristics.typeLine}
                </span>
                <p className={s.inspectFallbackRules}>
                  {object.identity.characteristics.rulesText ||
                    "No rules text."}
                </p>
              </>
            )}
          </div>
        )}

        {showAbilities && (
          <div
            className={s.onCardAbilityLayer}
            role="group"
            aria-label={`Activate ability on ${title}`}
          >
            {activatableAbilities.map((ability) => (
              <button
                key={ability.handle}
                type="button"
                className={s.onCardAbilityBand}
                disabled={commandPending}
                onClick={() => {
                  onActivateAbility(object, ability);
                  onClose();
                }}
              >
                <span className={s.onCardAbilityTag}>Activate</span>
                {ability.label}
              </button>
            ))}
          </div>
        )}
      </motion.div>

      {(showCastOrPlay || showSpecialActions) && (
        <div
          className={sheet.inspectActionRow}
          role="group"
          aria-label={`Actions for ${title}`}
        >
          {showCastOrPlay && onCastOrPlay && (
            <button
              type="button"
              className={sheet.inspectPrimaryActionButton}
              disabled={commandPending}
              onClick={() => {
                onCastOrPlay(object);
                onClose();
              }}
            >
              {castOrPlayLabel}
            </button>
          )}
          {showSpecialActions &&
            onSpecialAction &&
            specialActions.map((item) => (
              <button
                key={item.id}
                type="button"
                className={sheet.inspectActionButton}
                disabled={commandPending}
                onClick={() => {
                  onSpecialAction(object, item);
                  onClose();
                }}
              >
                {item.label}
              </button>
            ))}
        </div>
      )}
    </div>
  );
}
