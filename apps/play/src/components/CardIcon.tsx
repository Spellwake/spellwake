import { useId } from "react";
import { cardIcons, cardTypes, type CardIconName } from "@spellwake/card-renderer/card-icons";
import { controlTokens as t } from "@spellwake/ui/tokens";

const useGradientId = (name: string) => `sw-${name}-${useId().replace(/\W/g, "")}`;

/** Decorative symbols accompany a visible label or the parent card's accessible name.
 * `sculpted` lights the glyph like the brass stamps used on the table. */
export function CardIcon({ name, className, size = "1em", sculpted = false }: {
  name: Exclude<CardIconName, "loyalty">;
  className?: string | undefined;
  size?: number | string;
  sculpted?: boolean;
}) {
  const gradient = useGradientId("glyph");
  const path = cardIcons?.[name];
  if (!path) return null;
  return (
    <svg aria-hidden="true" className={className} data-card-icon={name}
      viewBox="0 0 64 64" width={size} height={size} fill="currentColor" overflow="visible">
      {sculpted && (
        <>
          <linearGradient id={gradient} x1="0" y1="0" x2="0" y2="1">
            <stop offset="0" stopColor={t.ink.primary} />
            <stop offset=".45" stopColor={t.ink.goldBright} />
            <stop offset="1" stopColor="#b9935a" />
          </linearGradient>
          <path fillRule="evenodd" d={path} fill="#050609" opacity=".8" transform="translate(0 4)" />
        </>
      )}
      <path fillRule="evenodd" d={path} fill={sculpted ? `url(#${gradient})` : undefined} />
    </svg>
  );
}

export function cardTypeIcon(label: string) {
  const name = cardTypes.find(type => type === label.toLowerCase());
  return name && cardIcons ? <CardIcon name={name} /> : null;
}

/** Silhouettes share one brass rim. The plate tint and outline tell them apart. */
const stamps = {
  loyalty: {
    width: 80,
    middle: 30.5,
    rim: "M40 9.5C46 9.5 50.5 7.6 54.5 4L77 11.5C73.6 22 73.4 33 75.4 47.5L40 60L4.6 47.5C6.6 33 6.4 22 3 11.5L25.5 4C29.5 7.6 34 9.5 40 9.5Z",
    plate: "M40 14.4C46.4 14.4 51.6 12.8 55.6 9.6L71 14.8C68.8 24.4 68.7 33.4 70.2 44L40 54.7L9.8 44C11.3 33.4 11.2 24.4 9 14.8L24.4 9.6C28.4 12.8 33.6 14.4 40 14.4Z",
    facet: "M40 14.4V54.7L9.8 44C11.3 33.4 11.2 24.4 9 14.8L24.4 9.6C28.4 12.8 33.6 14.4 40 14.4Z",
    lit: "#343b50",
    shade: "#0b0d14",
  },
  defense: {
    width: 64,
    middle: 30,
    rim: "M32 2C36.4 6.4 42 8.2 48 7.2L60 4C57 11.6 56.8 19 57.6 27C58.8 42.5 48.4 54.6 32 62C15.6 54.6 5.2 42.5 6.4 27C7.2 19 7 11.6 4 4L16 7.2C22 8.2 27.6 6.4 32 2Z",
    plate: "M32 8.6C36.8 12.2 42.4 13.4 48.6 12.4L52.6 11.3C51.6 17 51.9 22.4 52.5 28C53.3 39.8 45.4 49.6 32 56.2C18.6 49.6 10.7 39.8 11.5 28C12.1 22.4 12.4 17 11.4 11.3L15.4 12.4C21.6 13.4 27.2 12.2 32 8.6Z",
    facet: "M32 8.6V56.2C18.6 49.6 10.7 39.8 11.5 28C12.1 22.4 12.4 17 11.4 11.3L15.4 12.4C21.6 13.4 27.2 12.2 32 8.6Z",
    lit: "#4a2a26",
    shade: "#120a0b",
  },
} as const;

const numeralSize = [36, 30, 23, 18] as const;

function ValueStamp({ kind, value }: { kind: keyof typeof stamps; value: string }) {
  const rim = useGradientId("rim");
  const plate = useGradientId("plate");
  const stamp = stamps[kind];
  const text = value.trim().replace("-", "−");
  const size = numeralSize[Math.min(text.length, numeralSize.length) - 1] ?? numeralSize[0];
  return (
    <svg role="img" aria-label={value} data-card-icon={kind}
      viewBox={`0 0 ${stamp.width} 64`} width={`${stamp.width / 32}em`} height="2em"
      overflow="visible" style={{ verticalAlign: "middle", flexShrink: 0 }}>
      <linearGradient id={rim} x1="0" y1="0" x2=".35" y2="1">
        <stop offset="0" stopColor="#fbf0d6" />
        <stop offset=".38" stopColor={t.ink.gold} />
        <stop offset=".72" stopColor="#8f6c3b" />
        <stop offset="1" stopColor="#d3ae71" />
      </linearGradient>
      <linearGradient id={plate} x1="0" y1="0" x2="0" y2="1">
        <stop offset="0" stopColor={stamp.lit} />
        <stop offset=".75" stopColor={stamp.shade} />
      </linearGradient>
      {/* The dark keyline separates the stamp from any illustration behind it. */}
      <path d={stamp.rim} fill={`url(#${rim})`} stroke="#07080c" strokeWidth="4"
        strokeLinejoin="round" paintOrder="stroke" />
      <path d={stamp.plate} fill={`url(#${plate})`} stroke="#07080c" strokeOpacity=".7" strokeWidth="1.4" />
      <path d={stamp.facet} fill="#fff4dc" opacity=".07" />
      <text x={stamp.width / 2} y={stamp.middle + size * .355} textAnchor="middle"
        fill={t.ink.primary} stroke="#07080c" strokeWidth="3" strokeLinejoin="round" paintOrder="stroke"
        style={{ font: `800 ${size}PX ${t.font.face}`, fontVariantNumeric: "lining-nums", letterSpacing: 0 }}>
        {text}
      </text>
    </svg>
  );
}

export function LoyaltyBadge({ value }: { value: string }) {
  return <ValueStamp kind="loyalty" value={value} />;
}

export function DefenseBadge({ value }: { value: string }) {
  return <ValueStamp kind="defense" value={value} />;
}
