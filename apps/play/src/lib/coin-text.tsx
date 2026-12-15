import { Fragment, type ReactNode } from "react";
import { COIN_ICON_SRC } from "./coin-asset";

/** Placeholder token in copy strings that renders the inline Spellwake coin icon. */
export const COIN_TOKEN = "¤";

const COIN_TOKEN_PATTERN = /(\+?\d[\d,]*)\s*¤|¤/g;

/**
 * Renders any `¤` token in a toast or notice string as the approved inline
 * `coin.webp` symbol so UI copy never uses the word "coin" or "coins".
 */
export function formatCoinText(text: string): ReactNode {
  if (!text.includes(COIN_TOKEN)) return text;
  const parts: ReactNode[] = [];
  let lastIndex = 0;
  let key = 0;
  for (const match of text.matchAll(COIN_TOKEN_PATTERN)) {
    const start = match.index ?? 0;
    if (start > lastIndex) {
      parts.push(
        <Fragment key={key++}>{text.slice(lastIndex, start)}</Fragment>,
      );
    }
    const amount = match[1];
    parts.push(
      <span
        key={key++}
        style={{
          display: "inline-flex",
          alignItems: "center",
          gap: "0.24em",
          lineHeight: 1,
          fontVariantNumeric: "lining-nums tabular-nums",
          verticalAlign: "middle",
        }}
      >
        <img
          src={COIN_ICON_SRC}
          alt=""
          aria-hidden="true"
          style={{
            width: "1.05em",
            height: "1.05em",
            display: "block",
            objectFit: "contain",
            flexShrink: 0,
          }}
        />
        {amount && <span>{amount}</span>}
      </span>,
    );
    lastIndex = start + match[0].length;
  }
  if (lastIndex < text.length) {
    parts.push(<Fragment key={key++}>{text.slice(lastIndex)}</Fragment>);
  }
  return <>{parts}</>;
}
