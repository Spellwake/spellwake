// Geometry is injected from the approved 60 × 70 runtime SVG at build time.
declare const __SPELLWAKE_PATHS__:
  readonly [string, string, string, string] | null;

function officialSpellwakeLogoSvg(
  uid: string,
  cx: number,
  cy: number,
  scale: number,
  opacity: number,
  mode: "gold" | "silver" | "tinted",
  tintColor = "#d9b772",
): string {
  if (typeof __SPELLWAKE_PATHS__ === "undefined" || !__SPELLWAKE_PATHS__)
    return "";
  const [upper, upperEdge, lower, lowerEdge] = __SPELLWAKE_PATHS__;
  const tx = (cx - 30 * scale).toFixed(1);
  const ty = (cy - 35 * scale).toFixed(1);
  if (mode === "gold") {
    return `<defs>
      <linearGradient id="${uid}-ur" x1="23" y1="7" x2="47" y2="53" gradientUnits="userSpaceOnUse">
        <stop stop-color="#ffd686"/><stop offset=".4" stop-color="#ffbd5f"/>
        <stop offset=".75" stop-color="#ef9c3c"/><stop offset="1" stop-color="#dc973b"/>
      </linearGradient>
      <linearGradient id="${uid}-uh" x1="24" y1="8" x2="34" y2="35" gradientUnits="userSpaceOnUse">
        <stop stop-color="#fff1bc" stop-opacity=".75"/><stop offset="1" stop-color="#ffe8a2" stop-opacity=".2"/>
      </linearGradient>
      <linearGradient id="${uid}-ll" x1="10" y1="19" x2="29" y2="59" gradientUnits="userSpaceOnUse">
        <stop stop-color="#ffd98e"/><stop offset=".34" stop-color="#f5b256"/>
        <stop offset=".66" stop-color="#ef9c3e"/><stop offset="1" stop-color="#d8822a"/>
      </linearGradient>
    </defs>
    <g transform="translate(${tx},${ty}) scale(${scale})" opacity="${opacity}">
      <path fill="url(#${uid}-ur)" fill-rule="evenodd" d="${upper}"/>
      <path fill="url(#${uid}-uh)" d="${upperEdge}"/>
      <path fill="url(#${uid}-ll)" fill-rule="evenodd" d="${lower}"/>
      <path fill="#ffe9ab" opacity=".55" d="${lowerEdge}"/>
    </g>`;
  }
  if (mode === "silver") {
    return `<defs>
      <linearGradient id="${uid}-sr" x1="20" y1="6" x2="48" y2="56" gradientUnits="userSpaceOnUse">
        <stop stop-color="#f2f6ff"/><stop offset=".42" stop-color="#cfd9ee"/>
        <stop offset=".78" stop-color="#9fb0d4"/><stop offset="1" stop-color="#7c8eb5"/>
      </linearGradient>
      <linearGradient id="${uid}-sl" x1="8" y1="18" x2="32" y2="62" gradientUnits="userSpaceOnUse">
        <stop stop-color="#e8effc"/><stop offset=".48" stop-color="#bcc8e2"/>
        <stop offset="1" stop-color="#8799bf"/>
      </linearGradient>
    </defs>
    <g transform="translate(${tx},${ty}) scale(${scale})" opacity="${opacity}">
      <path fill="url(#${uid}-sr)" fill-rule="evenodd" d="${upper}"/>
      <path fill="#ffffff" fill-opacity=".42" d="${upperEdge}"/>
      <path fill="url(#${uid}-sl)" fill-rule="evenodd" d="${lower}"/>
      <path fill="#ffffff" opacity=".4" d="${lowerEdge}"/>
    </g>`;
  }
  return `<g transform="translate(${tx},${ty}) scale(${scale})" opacity="${opacity}">
    <path fill="${tintColor}" fill-rule="evenodd" d="${upper}"/>
    <path fill="${tintColor}" opacity="0.88" fill-rule="evenodd" d="${lower}"/>
  </g>`;
}

type Emblem = "gold" | "silver" | "tinted";

function trace(d: string, width = 1.6, opacity = 0.86) {
  return `<path d="${d}" stroke-width="${width}" opacity="${opacity}"/>`;
}
function ink(d: string, opacity = 0.95) {
  return `<path d="${d}" fill="currentColor" fill-rule="evenodd" stroke="none" opacity="${opacity}"/>`;
}
function ring(r: number, width = 1.5, opacity = 0.84) {
  return `<circle r="${r}" stroke-width="${width}" opacity="${opacity}"/>`;
}
function at(x: number, y: number, detail: string) {
  return `<g transform="translate(${x} ${y})">${detail}</g>`;
}
function mirror(detail: string) {
  return detail + `<g transform="scale(-1 1)">${detail}</g>`;
}
function quarters(detail: string) {
  return mirror(detail + `<g transform="scale(1 -1)">${detail}</g>`);
}
function radial(n: number, motif: (i: number) => string) {
  return Array.from(
    { length: n },
    (_, i) => `<g transform="rotate(${(360 * i) / n})">${motif(i)}</g>`,
  ).join("");
}
const spark = ink("M0 -10Q1 -1 8 0Q1 1 0 10Q-1 1 -8 0Q-1 -1 0 -10Z");
const lozenge = ink("M0 -5L8 0L0 5L-8 0Z");

// Thin rules keep the all-over motifs and sky free of corner ornaments.
const fineFrame =
  '<rect x="-294" y="-174" width="588" height="348" rx="6" stroke-width="1.25" opacity=".52"/>';
const doubleFrame =
  fineFrame +
  '<rect x="-288" y="-168" width="576" height="336" rx="4" stroke-width=".8" opacity=".32"/>';

function pressedCrest(scale: number) {
  // Measure from the painted flame, excluding the viewBox whitespace.
  // Include the lower lip so the visible right and bottom margins agree.
  const margin = 14;
  const x = 640 - margin - 22.66 * scale;
  const y = 400 - margin - 30.4 * scale - 1.25;
  const stamp = (dy: number, tint: string, opacity: number) =>
    officialSpellwakeLogoSvg(
      "stamp",
      x,
      y + dy,
      scale,
      opacity,
      "tinted",
      tint,
    );
  return (
    stamp(1.25, "#85909e", 0.72) +
    stamp(-1.2, "#030509", 1) +
    stamp(0, "url(#inset)", 1)
  );
}

function constellation(points: readonly [number, number][]) {
  const nodes = points
    .map(([x, y], i) =>
      at(
        x,
        y,
        i % 3 === 1
          ? '<circle r="11" stroke="none" fill="url(#halo)"/>' + spark
          : '<circle r="2.4" stroke="none" fill="#fff3cf"/>',
      ),
    )
    .join("");
  return (
    trace("M" + points.map((p) => p.join(" ")).join("L"), 1.15, 0.58) + nodes
  );
}
function nightSky() {
  // Fixed sky positions keep the same engraving in every texture and thumbnail.
  let seed = 137;
  const random = () => {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    return seed / 4294967296;
  };
  const dust = Array.from({ length: 238 }, (_, i) => {
    const x = Math.round(random() * 574) - 287,
      y = Math.round(random() * 334) - 167;
    if (x * x + y * y < 72 * 72) return "";
    return `<circle cx="${x}" cy="${y}" r="${i % 9 === 0 ? 1.65 : i % 4 === 0 ? 1.15 : 0.76}" opacity="${(0.28 + 0.64 * random()).toFixed(2)}"/>`;
  }).join("");
  return (
    `<defs>
 <radialGradient id="halo"><stop stop-color="#d6edff" stop-opacity=".57"/><stop offset="1" stop-color="#9bcfff" stop-opacity="0"/></radialGradient>
 <radialGradient id="mist"><stop stop-color="#5474bb" stop-opacity=".45"/><stop offset="1" stop-color="#524a9d" stop-opacity="0"/></radialGradient>
 </defs>
 <g stroke="none"><ellipse rx="335" ry="87" transform="rotate(-23)" fill="url(#mist)"/><g fill="#e2efff">${dust}</g></g>` +
    ring(132, 1, 0.26) +
    trace("M-293 88Q0 -119 293 88M0 -174V-75M0 75V174", 1, 0.27) +
    constellation([
      [-255, -37],
      [-224, -87],
      [-170, -73],
      [-138, -109],
      [-88, -96],
    ]) +
    constellation([
      [-258, 103],
      [-209, 59],
      [-174, 82],
      [-184, 127],
      [-209, 59],
      [-135, 38],
    ]) +
    constellation([
      [92, 52],
      [146, 95],
      [185, 61],
      [232, 100],
      [266, 86],
    ]) +
    constellation([
      [83, -93],
      [126, -65],
      [163, -112],
      [210, -91],
      [224, -36],
      [164, -54],
      [163, -112],
    ])
  );
}

function moonBand() {
  const phases = mirror(
    ink(
      "M72 -12A12 12 0 0 0 72 12A6 12 0 0 0 72 -12Z M144 -11A11 11 0 0 0 144 11Z M220 -10A11 11 0 1 0 220 10Q207 0 220 -10Z",
      0.91,
    ) +
      trace("M22 0H51 M90 0H124 M162 0H196 M236 0H258", 0.95, 0.46) +
      at(268, 0, '<circle r="2" fill="currentColor"/>'),
  );
  return (
    phases +
    '<circle r="13" fill="currentColor" stroke="none"/>' +
    ring(17, 1, 0.54)
  );
}

function wovenField(kind: "hex" | "diamond") {
  // A narrow gap between cells keeps the ground visible at the joins.
  const pattern =
    kind === "hex"
      ? '<pattern id="weave" width="42" height="76" x="-21" y="-38" patternUnits="userSpaceOnUse"><path d="M21 18L38.32 28V48L21 58L3.68 48V28Z M0 20L17.32 10V0 M0 56L17.32 66V76 M42 20L24.68 10V0 M42 56L24.68 66V76"/></pattern>'
      : '<pattern id="weave" width="46" height="48" x="-23" y="-24" patternUnits="userSpaceOnUse"><path d="M23 2L44 24L23 46L2 24Z"/></pattern>';
  return `<defs><g stroke-width=".9">${pattern}</g></defs>
 <rect x="-288" y="-168" width="576" height="336" fill="url(#weave)" stroke="none" opacity="${kind === "hex" ? 0.18 : 0.15}"/>`;
}

function design(slug: string) {
  function print(
    field: string,
    rim: string,
    metal: string,
    mode: Emblem,
    scale: number,
    pattern: string,
    {
      tint = metal,
      border,
      sideways = false,
    }: { tint?: string; border?: string; sideways?: boolean } = {},
  ) {
    const minimal = slug === "monolith-minimal";
    const flame = minimal
      ? pressedCrest(scale)
      : officialSpellwakeLogoSvg("crest", 320, 200, scale, 1, mode, tint);
    const frame =
      border ??
      trace(
        "M-276 -177H276L297 -156V156L276 177H-276L-297 156V-156Z",
        1.35,
        0.64,
      ) +
        quarters(
          trace("M230 -167H271L287 -151V-113", 1.2, 0.68) +
            ink("M278 -146L266 -158H278Z"),
        );
    return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 640 400" width="1600" height="1000">
   <defs><radialGradient id="ground" r="69%"><stop stop-color="${field}"/><stop offset="1" stop-color="${rim}"/></radialGradient></defs>
   <rect width="640" height="400" fill="url(#ground)"/>
   <g transform="translate(320 200)" color="${metal}" stroke="currentColor" fill="none" stroke-linejoin="round" stroke-linecap="round">${frame}${pattern}</g>
   ${sideways ? `<g transform="rotate(90 320 200)">${flame}</g>` : flame}</svg>`;
  }
  switch (slug) {
    case "obsidian-and-brass":
      return print(
        "#202126",
        "#07080b",
        "#e2b765",
        "gold",
        2.2,
        quarters(
          trace(
            "M0 -131H37L101 -67V-34L126 -9H232L248 -25H269 M0 -119H32L89 -62V-30L121 0",
            1.8,
          ) +
            trace("M69 -123L114 -78V-47L137 -24H203L241 -62H260", 1.2, 0.74) +
            ink("M129 -67V-50L145 -34H187L155 -41Z"),
        ) + mirror(at(261, 0, lozenge)),
      );
    case "slate-filigree":
      return print(
        "#324359",
        "#111a27",
        "#c6d9ec",
        "silver",
        1.8,
        quarters(
          trace(
            "M0 -133C0 -88 68 -114 77 -59C90 26 179 -38 140 -71C106 -99 83 -46 119 -44C158 -43 183 -127 239 -77",
            2,
          ) +
            trace(
              "M18 -140C67 -110 114 -140 157 -85M77 -59Q64 -5 105 0M145 -26Q192 -69 247 -37",
              1.25,
              0.68,
            ) +
            ink("M153 -58Q181 -94 212 -82Q179 -77 153 -58Z"),
        ) + mirror(trace("M128 0H223") + at(238, 0, spark)),
      );
    case "astral-compass":
      return print(
        "#1b3860",
        "#091225",
        "#f4d38b",
        "gold",
        1.65,
        ring(67) +
          ring(105, 1.4, 0.66) +
          radial(8, (i) =>
            ink(
              i % 2
                ? "M0 -126L8 -91L0 -74L-8 -91Z"
                : "M0 -157L13 -92L0 -73L-13 -92Z M0 -125L6 -92L0 -84L-6 -92Z",
            ),
          ) +
          radial(48, (i) =>
            i % 6
              ? trace(i % 3 ? "M0 -111V-117" : "M0 -111V-124", 1.7, 0.8)
              : "",
          ) +
          mirror(ink("M171 0L198 -6L266 0L198 6Z")),
      );
    case "archivists-vellum":
      return print(
        "#f4e8cb",
        "#be9e6a",
        "#6f4224",
        "tinted",
        1.78,
        quarters(
          trace(
            "M0 -126Q27 -90 68 -90V-55Q68 -14 104 0M0 -142Q35 -100 80 -100V-59Q80 -17 129 0",
            1.7,
          ) +
            trace(
              "M95 -95Q159 -61 231 -94V-24Q176 5 117 -25 M110 -65Q153 -45 214 -66",
              1.45,
              0.73,
            ) +
            ink("M101 -117Q153 -69 245 -114Q154 -89 101 -117Z"),
        ) + mirror(at(252, 0, lozenge) + at(176, 0, spark)),
      );
    case "arcane-orrery":
      return print(
        "#292f62",
        "#090a20",
        "#efd597",
        "gold",
        1.7,
        ring(69) +
          ring(129, 1.3, 0.58) +
          [-24, 24]
            .map(
              (a) =>
                `<g transform="rotate(${a})"><ellipse rx="229" ry="77" stroke-width="1.7"/>${mirror(at(229, 0, ring(11, 1.6) + ring(3, 6)))}</g>`,
            )
            .join("") +
          radial(4, () => at(0, -129, spark)),
      );
    case "fivefold-mana-star": {
      const gems = ["#fff1c5", "#60bbff", "#bb9adb", "#fb785c", "#6fd58b"];
      return print(
        "#282e3e",
        "#0b0e17",
        "#e5d5ae",
        "gold",
        1.31,
        ring(125, 1.55, 0.7) +
          radial(
            5,
            (i) =>
              trace("M0 -125L66 -21L0 -65L-66 -21Z", 1.8) +
              `<g transform="translate(0 -125)" color="${gems[i]}" stroke="currentColor"><circle r="18" fill="#101320" stroke-width="2.5"/>${ink("M0 -13L10 0L0 13L-10 0Z")}</g>`,
          ) +
          mirror(
            trace("M146 0H236 M167 -10H215 M167 10H215") + at(249, 0, spark),
          ),
      );
    }
    case "gilded-sunburst":
      return print(
        "#24503a",
        "#091c16",
        "#e9c575",
        "gold",
        1.95,
        radial(24, (i) => {
          const a = (i * Math.PI) / 12;
          const end =
            1 /
            Math.max(Math.abs(Math.sin(a)) / 287, Math.abs(Math.cos(a)) / 167);
          return trace(
            `M0 -82V-${end.toFixed(2)}`,
            i % 2 ? 1.15 : 1.55,
            i % 2 ? 0.38 : 0.59,
          );
        }) +
          '<circle r="81" fill="#0c281e" stroke-width="1.8"/>' +
          ring(74, 1, 0.52),
        { border: doubleFrame },
      );
    case "crimson-sanctum":
      return print(
        "#671d31",
        "#250712",
        "#e9ae72",
        "gold",
        1.88,
        mirror(
          trace(
            "M0 -153Q79 -107 79 -40V72L0 142 M0 -137Q66 -98 66 -40V67L0 125",
            2,
          ) +
            trace(
              "M95 83V-9Q95 -71 146 -112Q197 -71 197 -9V83L146 49Z M111 56V-8Q111 -64 146 -92Q181 -64 181 -8V56L146 33Z",
              1.5,
              0.85,
            ) +
            ink("M146 -62L155 -21L146 14L137 -21Z M214 91V-46L226 -64V40Z") +
            at(146, 87, spark),
        ),
      );
    case "verdant-leylines":
      return print(
        "#1a493a",
        "#071c18",
        "#aedfa7",
        "tinted",
        1.82,
        quarters(
          Array.from({ length: 4 }, (_, i) =>
            trace(
              `M0 -${88 + i * 17} C82 -${88 + i * 17} 75 -${16 + i * 22} 143 -${16 + i * 22} S211 -${97 + i * 10} 264 -${97 + i * 10}`,
              i === 1 ? 2.5 : 1.45,
              0.91 - 0.125 * i,
            ),
          ).join("") + ink("M181 -12Q204 -36 246 -39Q217 -12 181 -12Z"),
        ) + mirror(at(143, 0, lozenge)),
        { sideways: true },
      );
    case "celestial-meridian":
      return print(
        "#172d56",
        "#060c1c",
        "#d3e5ff",
        "silver",
        1.84,
        nightSky(),
        { border: fineFrame },
      );
    case "sunken-foundry":
      return print(
        "#3c2a26",
        "#150f11",
        "#eeae75",
        "tinted",
        1.65,
        radial(
          8,
          () =>
            trace("M-43 -103H-19V-119H19V-103H43", 2.6) +
            ink("M-5 -84L0 -95L5 -84L0 -73Z"),
        ) +
          ring(66) +
          quarters(
            trace(
              "M110 -102H207L244 -65V-27H198L167 -58H127 M128 -82H202L224 -60V-47H205L179 -73",
              1.6,
            ) + ink("M138 -25H164L181 -8H138Z"),
          ) +
          mirror(at(245, 0, ring(9, 3))),
      );
    case "alchemists-circle":
      return print(
        "#2b1b39",
        "#100a17",
        "#cfaee0",
        "tinted",
        1.55,
        '<g opacity=".41">' +
          ring(139, 1.5, 0.7) +
          ring(122, 1, 0.54) +
          trace(
            "M0 -122L105.66 61H-105.66Z M0 122L105.66 -61H-105.66Z",
            1.65,
            0.77,
          ) +
          trace("M-86 -86H86V86H-86Z", 1, 0.4) +
          radial(
            6,
            () =>
              at(0, -122, '<circle r="4" fill="#251630" stroke-width="1.5"/>') +
              trace("M0 -131V-139", 1.4, 0.77),
          ) +
          "</g>",
        { border: fineFrame, tint: "#a787b9" },
      );
    case "ivory-cathedral":
      return print(
        "#f4eee0",
        "#cec2a9",
        "#43382c",
        "tinted",
        1.44,
        ring(131, 1.6, 0.74) +
          ring(125, 1, 0.5) +
          radial(12, (i) =>
            i % 2
              ? trace("M0 -112Q-28 -93 0 -58Q28 -93 0 -112Z", 1.85, 0.76)
              : ink("M0 -99Q-23 -89 0 -55Q23 -89 0 -99Z", 0.37),
          ) +
          '<circle r="63" fill="#2d2924" stroke="#97764b" stroke-width="2"/><circle r="56" stroke="#efe0c0" stroke-dasharray="1 4" opacity=".72"/>',
        { border: doubleFrame, tint: "#fff6e2" },
      );
    case "tidal-cartography":
      return print(
        "#104858",
        "#061922",
        "#9adddb",
        "tinted",
        1.82,
        ring(70, 1.5, 0.91) +
          ring(79, 1, 0.6) +
          radial(32, (i) =>
            trace(i % 4 ? "M0 -80V-84" : "M0 -80V-91", 1.4, 0.64),
          ) +
          quarters(
            trace(
              "M0 -154L65 -65L144 0 M0 -96L65 -65L90 0 M65 -65L243 -141",
              1.45,
              0.89,
            ) +
              trace(
                "M102 -65Q183 -105 264 -73 M132 -77Q184 -94 232 -79",
                1,
                0.38,
              ) +
              ink("M78 -79L94 -111L190 -126Z", 0.72) +
              trace(
                "M119 -21Q141 -45 176 -27C212 -8 233 -47 267 -31 M96 -40Q128 -66 169 -50C218 -30 221 -72 267 -55",
                1.8,
                0.88,
              ),
          ) +
          mirror(
            trace("M144 0C168 -21 183 17 211 0S249 -13 268 -8", 2) +
              at(245, -142, spark) +
              at(245, 142, spark),
          ),
        { sideways: true },
      );
    case "ember-crucible":
      return print(
        "#2e1e1a",
        "#120b0a",
        "#e38452",
        "gold",
        1.95,
        wovenField("hex"),
        { border: doubleFrame },
      );
    case "moonphase-archive":
      return print(
        "#282044",
        "#100c1e",
        "#d8e2fc",
        "silver",
        1.95,
        at(0, -132, moonBand()) + at(0, 132, moonBand()),
        { border: doubleFrame },
      );
    case "heraldic-diamond":
      return print(
        "#1b2838",
        "#0d141f",
        "#d4b26a",
        "gold",
        1.95,
        wovenField("diamond"),
        { border: doubleFrame },
      );
    case "monolith-minimal":
      return print(
        "#1f2228",
        "#111419",
        "#939da9",
        "tinted",
        0.58,
        '<defs><linearGradient id="inset" x2="0" y2="1"><stop stop-color="#272c35"/><stop offset="1" stop-color="#515964"/></linearGradient></defs>',
        { border: "" },
      );
    default:
      return null;
  }
}
const prints = new Map<string, string>();
/** Branded print plates only. Collector, material and art mats have separate compositors. */
export function buildBrandPlaymatSvg(slug: string): string | null {
  const cached = prints.get(slug);
  if (cached) return cached;
  const svg = design(slug);
  if (svg) prints.set(slug, svg);
  return svg;
}
