import { isValidElement, useEffect, useId, useMemo, useState, type ReactNode } from "react";
import {
  extractManaSymbolTokens,
  preloadManaSymbols,
  renderCardFrameSvg,
  type CardFrameAccent,
  type StackTriggerFrameInput,
} from "@spellwake/card-renderer";
import * as s from "./stack.css";

export interface TriggeredAbilityContent {
  name: string;
  /** Optional artwork URL rendered inside the unified 1062x1482 stack trigger frame. */
  artUrl?: string | null;
  /** Whether `artUrl` is pre-cropped artwork (`"art"`) or a full 5:7 printed card face (`"full_card"`). */
  artSourceKind?: "art" | "full_card";
  /** Optional color-identity pinline accent for the stack trigger frame. */
  frameAccent?: CardFrameAccent;
  /** Legacy artwork element; if `artUrl` is omitted and `art` is an `<img>`, its `src` is used. */
  art?: ReactNode;
  typeLabel: string;
  effect: string;
}

function extractImageSrc(node: ReactNode): string | null {
  if (!isValidElement(node)) return null;
  const props = node.props as { src?: unknown } | null;
  return typeof props?.src === "string" && props.src.trim().length > 0
    ? props.src
    : null;
}

/**
 * Stack ability face rendered directly through `@spellwake/card-renderer` (`kind: "stack_trigger"`).
 * Short effects with art render in illustrated mode; longer effects expand into full-height text mode.
 */
export function TriggeredAbilityFace({
  name,
  art,
  artUrl,
  artSourceKind,
  frameAccent,
  typeLabel,
  effect,
}: TriggeredAbilityContent) {
  const reactId = useId().replace(/[^a-zA-Z0-9_-]/g, "");
  const resolvedArtUrl = artUrl ?? extractImageSrc(art);
  const illustrated = Boolean(resolvedArtUrl) && effect.trim().length <= 100;
  const [symbolVersion, setSymbolVersion] = useState(0);

  useEffect(() => {
    const tokens = extractManaSymbolTokens(effect);
    if (tokens.length === 0) return;
    let active = true;
    void preloadManaSymbols(tokens).then((updated) => {
      if (active && updated) setSymbolVersion((v) => v + 1);
    });
    return () => {
      active = false;
    };
  }, [effect]);

  const svgMarkup = useMemo(() => {
    void symbolVersion;
    const frameInput: StackTriggerFrameInput = {
      kind: "stack_trigger",
      name,
      typeLabel,
      effect,
      artUrl: resolvedArtUrl,
      illustrated,
      idPrefix: `sw-${reactId}`,
      ...(artSourceKind ? { artSourceKind } : {}),
      ...(frameAccent ? { frameAccent } : {}),
    };
    return renderCardFrameSvg(frameInput);
  }, [name, typeLabel, effect, resolvedArtUrl, illustrated, reactId, artSourceKind, frameAccent, symbolVersion]);

  return (
    <div className={s.ability} data-illustrated={illustrated}>
      <div
        role="img"
        aria-label={[name, typeLabel, effect].filter(Boolean).join(". ")}
        style={{ aspectRatio: "1062 / 1482", width: "100%", userSelect: "none" }}
        // Self-contained SVG built strictly from XML-escaped strings and bundled Scryfall vectors.
        dangerouslySetInnerHTML={{ __html: svgMarkup }}
      />
    </div>
  );
}
