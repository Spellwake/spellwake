import { useState, type ReactElement } from "react";
import {
  DEFAULT_UNBADGED_SEAL_ID,
  PATREON_TIER_PALETTES,
  formatRankLabel,
  getUnlockedPatreonTiers,
  parsePatreonTier,
  parsePortraitBadgeSelection,
  pickHighestRank,
  portraitSealLabel,
  rankToSealId,
  resolvePortraitSealId,
  type PatreonTier,
  type PortraitSealId,
} from "@spellwake/rank-emblem/spec";
import {
  ActionButton,
  Dialog,
  FeedbackMessages,
  RadioGroup,
} from "@spellwake/ui";
import type {
  AccountSettingsSource,
  BadgeChoice,
  Portrait as PortraitData,
} from "../../account/account-sources";
import { Portrait } from "../../account/Portrait";
import { seal2dUrl } from "../../account/seal-assets";
import { useCommand, useNotice } from "./operation";
import * as s from "./account.css";

type Badges = NonNullable<
  Extract<AccountSettingsSource, { status: "ready" }>["badges"]
>;

function SealThumb({ sealId }: { sealId: PortraitSealId }): ReactElement {
  return (
    <img
      className={s.badgeThumb}
      src={seal2dUrl(sealId)}
      alt=""
      aria-hidden="true"
      draggable={false}
    />
  );
}

/**
 * Chooses the portrait seal badge worn on the player's profile and general surfaces.
 * Defaults to No badge (slim weathered pewter ring); every player may equip My rank
 * (highest competitive rank across all formats), and Patrons unlock downward access
 * to every supporter seal up to their active tier.
 */
export function BadgeEditor({
  portrait,
  badge,
  badges,
  onClose,
}: {
  portrait: PortraitData | null;
  badge: BadgeChoice;
  badges: Badges;
  onClose: () => void;
}): ReactElement {
  const [choice, setChoice] = useState<BadgeChoice>(badge);
  const command = useCommand();
  const notice = useNotice();

  const unlockedPatreon = getUnlockedPatreonTiers(badges.activePatreonTier);
  const highestResolved = badges.highestRank
    ? pickHighestRank([badges.highestRank])
    : null;
  const highestRankSealId = rankToSealId(badges.highestRank);
  const rankOptionLabel = highestResolved
    ? `My rank · ${formatRankLabel(highestResolved.tier, highestResolved.division)}`
    : "My rank · Unranked";

  // If the account wears a Patreon seal it no longer qualifies for, keep it visible as disabled so it can be removed.
  const currentPatreonTier: PatreonTier | null = badge.startsWith("patreon:")
    ? parsePatreonTier(badge.slice("patreon:".length))
    : null;
  const extraExpiredTier =
    currentPatreonTier && !unlockedPatreon.includes(currentPatreonTier)
      ? currentPatreonTier
      : null;

  const previewSealId = resolvePortraitSealId({
    context: "profile",
    selectedBadge: choice,
    activePatreonTier: badges.activePatreonTier,
    highestRank: badges.highestRank,
  });

  const save = (): void => {
    notice.say("Saving badge…", "working");
    void command
      .run(() => badges.save(choice))
      .then((outcome) => {
        if (outcome?.status === "success") onClose();
        else if (outcome) notice.say(outcome.message);
      });
  };

  return (
    <Dialog
      open
      title="Badge"
      subtitle="Competitive matches always show your rank for that format."
      size="compact"
      busy={command.isBusy}
      onClose={onClose}
      actions={
        <>
          <ActionButton
            className={s.action}
            disabled={command.isBusy}
            onClick={onClose}
          >
            Cancel
          </ActionButton>
          <ActionButton
            className={s.action}
            emphasis="primary"
            disabled={choice === badge}
            pending={command.isBusy}
            onClick={save}
          >
            Save
          </ActionButton>
        </>
      }
    >
      <div className={s.badgeBody}>
        <div className={s.badgePreview}>
          <Portrait
            portrait={portrait}
            sealId={previewSealId}
            diameter={168}
            interactive3D
            label={`Badge preview: ${portraitSealLabel(previewSealId)}`}
          />
          <span className={s.badgePreviewLabel}>
            {portraitSealLabel(previewSealId)}
          </span>
        </div>
        <span className={s.badgeRule} />
        <RadioGroup
          label="Badge"
          value={choice}
          disabled={command.isBusy}
          options={[
            {
              value: "none",
              label: "No badge",
              decoration: <SealThumb sealId={DEFAULT_UNBADGED_SEAL_ID} />,
            },
            {
              value: "rank",
              label: rankOptionLabel,
              decoration: <SealThumb sealId={highestRankSealId} />,
            },
            ...unlockedPatreon.map((tier) => ({
              value: `patreon:${tier}` as const,
              label: `${PATREON_TIER_PALETTES[tier].label} · Patreon`,
              decoration: <SealThumb sealId={`patreon-${tier}`} />,
            })),
            ...(extraExpiredTier
              ? [
                  {
                    value: `patreon:${extraExpiredTier}` as const,
                    label: `${PATREON_TIER_PALETTES[extraExpiredTier].label} · Patreon`,
                    decoration: (
                      <SealThumb sealId={`patreon-${extraExpiredTier}`} />
                    ),
                    disabled: true,
                  },
                ]
              : []),
          ]}
          onValueChange={(value) =>
            setChoice(
              parsePortraitBadgeSelection(value, badges.activePatreonTier),
            )
          }
        />
      </div>
      <div className={s.childNotice}>
        <FeedbackMessages
          label="Badge messages"
          presentation="toast"
          items={notice.items}
        />
      </div>
    </Dialog>
  );
}
