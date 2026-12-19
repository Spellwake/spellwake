import { cardIcons, cardTypes, loyaltyPath, type CardIconName } from "@spellwake/card-renderer/card-icons";
import { controlTokens as t } from "@spellwake/ui/tokens";

/** Decorative symbols accompany a visible label or the parent card's accessible name. */
export function CardIcon({ name, className, size = "1em" }: {
  name: Exclude<CardIconName, "loyalty">;
  className?: string | undefined;
  size?: number | string;
}) {
  const path = cardIcons?.[name];
  if (!path) return null;
  return (
    <svg aria-hidden="true" className={className} data-card-icon={name}
      viewBox="0 0 64 64" width={size} height={size} fill="currentColor">
      <path fillRule="evenodd" d={path} />
    </svg>
  );
}

export function cardTypeIcon(label: string) {
  const name = cardTypes.find(type => type === label.toLowerCase());
  return name && cardIcons ? <CardIcon name={name} /> : null;
}

/** The backing keeps the numeral cutouts legible over illustrated cards. */
export function LoyaltyBadge({ value }: { value: string }) {
  const path = loyaltyPath(value);
  if (!path || !cardIcons) return <>{value}</>;
  return (
    <svg role="img" aria-label={value} data-card-icon="loyalty"
      viewBox="0 0 80 64" width="2.5em" height="2em" style={{ verticalAlign: "middle" }}>
      <path d={cardIcons.loyalty} fill={t.ink.inverse} />
      <path d={path} fillRule="evenodd" fill="currentColor" />
    </svg>
  );
}
