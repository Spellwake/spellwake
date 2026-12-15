# `@spellwake/card-renderer`

Standalone, zero-dependency MTG card rendering engine for Spellwake.

## Contract

- **Input:** A plain JSON `CardFaceFrameInput` (card text, mana cost, type line, layout, frame style/effects, security stamp, art URL/data) plus static asset base URLs (`frameAssetBaseUrl`, `fontBaseUrl`).
- **Output:**
  - `resolveCardFrameSpec(input)` — declarative layer stack + measured frame geometry
  - `renderCardFrameSvg(input)` — `1062x1482` (300-DPI) vector SVG string
  - `composeCardFrameUrl(input, options)` — composited transparent-art-window frame PNG data URL
  - `renderCardFrameToCanvas(input, options)` / `renderCardFrameToPngBytes(input, options)` — rasterized `HTMLCanvasElement` or PNG bytes

## Ground-Truth Benchmark

Success is measured by feeding official Scryfall card JSON through this package and comparing the rendered PNGs directly against Wizards of the Coast printed cards:

```sh
python work/card-frame-audit/audit_metrics.py
```

Frame cavity geometry (`src/card-frame-geometry.generated.ts`) is extracted directly from the normalized canonical frame masters by `work/card-frame-intake/build_canonical_masters.py`.
