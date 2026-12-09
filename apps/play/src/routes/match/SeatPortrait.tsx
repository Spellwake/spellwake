import type { ReactElement } from "react";

const MEDALLIONS: readonly { bg: string; ring: string; ink: string }[] = [
  { bg: "linear-gradient(135deg, #4b3d25, #1b1710)", ring: "#d7b77c", ink: "#fff4d6" },
  { bg: "linear-gradient(135deg, #273e3b, #111b1a)", ring: "#7ec8c2", ink: "#e8faf8" },
  { bg: "linear-gradient(135deg, #47282b, #1c1012)", ring: "#d6948a", ink: "#fcebe8" },
  { bg: "linear-gradient(135deg, #27344a, #101621)", ring: "#8fb1de", ink: "#e8f0fc" },
  { bg: "linear-gradient(135deg, #3c3424, #17140e)", ring: "#c9b382", ink: "#f7f0de" },
  { bg: "linear-gradient(135deg, #2c3c2f, #111913)", ring: "#8fc29a", ink: "#eaf7ed" },
];

/**
 * Crisp circular Atelier player medallion used in top-bar seat pills and Spell Stack
 * controller badges when a player has no uploaded portrait photo.
 */
export function SeatPortrait({
  name,
  index,
}: {
  name: string;
  index: number;
}): ReactElement {
  const palette = MEDALLIONS[Math.abs(index) % MEDALLIONS.length]!;
  const initial = (name.trim()[0] ?? "P").toUpperCase();
  return (
    <span
      aria-hidden="true"
      style={{
        display: "grid",
        placeItems: "center",
        width: "100%",
        height: "100%",
        borderRadius: "50%",
        background: palette.bg,
        boxShadow: `inset 0 0 0 1.5px ${palette.ring}`,
        color: palette.ink,
        fontFamily: '"Lora", Georgia, serif',
        fontSize: "13px",
        fontWeight: 600,
        lineHeight: 1,
        userSelect: "none",
      }}
    >
      {initial}
    </span>
  );
}
