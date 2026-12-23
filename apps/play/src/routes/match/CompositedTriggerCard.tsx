import { useEffect, useId, useMemo, useState, type ReactElement } from "react";
import {
  composeResolvedCardFrameUrl,
  loadEmbeddedFontCss,
  markCardFontsLoadedInDom,
  preloadManaSymbolsForCardInput,
  renderCardFrameSvg,
  resolveCardFrameSpec,
  type CardFaceFrameInput,
  type CardFrameAccent,
} from "@spellwake/card-renderer";

export interface CompositedTriggerCardSpec {
  readonly name: string;
  readonly typeLine: string;
  readonly oracleText: string;
  readonly artUrl?: string | null | undefined;
  readonly artist?: string | null | undefined;
  readonly manaCost?: string | null | undefined;
  readonly frameAccent?: CardFrameAccent | undefined;
  readonly colorIndicator?: readonly ("W" | "U" | "B" | "R" | "G")[] | undefined;
  readonly isLegendary?: boolean | undefined;
}

export function buildFrameInput(
  spec: CompositedTriggerCardSpec,
  idPrefix: string,
): CardFaceFrameInput {
  return {
    kind: "card_face",
    layout: "normal",
    rarity: "common",
    frameStyle: "modern",
    borderColor: "black",
    securityStamp: "none",
    frameAccent: spec.colorIndicator?.length ? "auto" : (spec.frameAccent ?? "auto"),
    collector: null,
    hideCollectorFooter: true,
    setSymbolUrl: "/logo.svg",
    face: {
      name: spec.name,
      manaCost: null,
      typeLine: spec.typeLine,
      oracleText: spec.oracleText,
      artUrl: spec.artUrl ?? null,
      artist: spec.artist ?? null,
      ...(spec.colorIndicator?.length
        ? { colorIndicator: [...spec.colorIndicator] }
        : {}),
      power: null,
      toughness: null,
      loyalty: null,
      defense: null,
    },
    idPrefix,
  };
}

/**
 * Renders a triggered ability using Spellwake's real 1062x1482 custom card frame
 * compositor (`/card-frames/` textured MTG plates, dual-color blends, Scryfall
 * artwork crop, authentic card typography, and Scryfall mana symbols).
 */
export function CompositedTriggerCard({
  spec,
  className,
}: {
  spec: CompositedTriggerCardSpec;
  className?: string | undefined;
}): ReactElement {
  const idPrefix = `swct-${useId().replace(/[^a-zA-Z0-9_-]/g, "")}`;
  const baseInput = useMemo(() => buildFrameInput(spec, idPrefix), [spec, idPrefix]);
  const frameSpec = useMemo(() => resolveCardFrameSpec(baseInput), [baseInput]);

  const [compositedFrameUrl, setCompositedFrameUrl] = useState<string | null>(null);
  const [embeddedFontCss, setEmbeddedFontCss] = useState<string | null>(null);
  const [symbolVersion, setSymbolVersion] = useState(0);

  useEffect(() => {
    let active = true;
    void Promise.all([
      composeResolvedCardFrameUrl(frameSpec),
      loadEmbeddedFontCss(),
      typeof document !== "undefined" ? document.fonts?.ready : Promise.resolve(),
    ]).then(([url, fontCss]) => {
      if (!active) return;
      if (fontCss) {
        markCardFontsLoadedInDom(true);
        setEmbeddedFontCss(fontCss);
      }
      if (url) setCompositedFrameUrl(url);
    });
    return () => {
      active = false;
    };
  }, [frameSpec]);

  useEffect(() => {
    let active = true;
    void preloadManaSymbolsForCardInput(baseInput).then((updated) => {
      if (active && updated) setSymbolVersion((v) => v + 1);
    });
    return () => {
      active = false;
    };
  }, [baseInput]);

  const svgMarkup = useMemo(() => {
    void symbolVersion;
    return renderCardFrameSvg({
      ...baseInput,
      ...(embeddedFontCss ? { embeddedFontCss } : {}),
      ...(compositedFrameUrl
        ? {
            compositedFrameUrl,
            compositedFrameGeometry: frameSpec.geometry,
          }
        : {}),
    });
  }, [baseInput, compositedFrameUrl, embeddedFontCss, frameSpec, symbolVersion]);

  return (
    <div
      className={className}
      role="img"
      data-trigger-ready={compositedFrameUrl ? "true" : "pending"}
      aria-label={`${spec.name} — ${spec.typeLine}. ${spec.oracleText}`}
      style={{
        aspectRatio: "1062 / 1482",
        width: "100%",
        borderRadius: "4.6%",
        overflow: "hidden",
        userSelect: "none",
      }}
      // Self-contained SVG built strictly from XML-escaped strings, bundled frame plates, and Scryfall artwork.
      dangerouslySetInnerHTML={{ __html: svgMarkup }}
    />
  );
}
