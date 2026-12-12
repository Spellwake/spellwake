/** Print coordinates are centred on the mat. The compositor adds the stitching
 * and any wear after the print is complete. */
type Drawing = ReturnType<typeof drawing>;
type Print = {
  ground: string;
  rim: string;
  foil: string;
  draw: (d: Drawing) => void;
};

function drawing(ctx: CanvasRenderingContext2D, foil: string) {
  function line(path: string | Path2D, alpha = 0.65, width = 3, color = foil) {
    ctx.globalAlpha = alpha;
    ctx.strokeStyle = color;
    ctx.lineWidth = width;
    ctx.stroke(typeof path === "string" ? new Path2D(path) : path);
  }

  function fill(path: string, alpha = 0.92, color = foil) {
    ctx.globalAlpha = alpha;
    ctx.fillStyle = color;
    ctx.fill(new Path2D(path), "evenodd");
  }

  function ring(
    radius: number,
    alpha = 0.58,
    width = 3,
    height = radius,
    tilt = 0,
  ) {
    const p = new Path2D();
    p.ellipse(0, 0, radius, height, tilt, 0, 2 * Math.PI);
    line(p, alpha, width);
  }

  function repeat(count: number, motif: (index: number) => void) {
    ctx.save();
    for (let i = 0; i < count; i++) {
      motif(i);
      ctx.rotate((2 * Math.PI) / count);
    }
    ctx.restore();
  }

  // Reflect the same path so markers land at precisely the same distance
  // from the centre even on a very small picker tile.
  function mirror(motif: () => void) {
    ctx.save();
    motif();
    ctx.scale(-1, 1);
    motif();
    ctx.restore();
  }

  return { line, fill, ring, repeat, mirror };
}

function moonlit({ line, fill, ring, mirror }: Drawing) {
  ring(306, 0.42);
  ring(240, 0.74);
  fill(
    "M0 -173 Q14 -14 145 0 Q14 14 0 173 Q-14 14 -145 0 Q-14 -14 0 -173Z M0 -41L25 0L0 41L-25 0Z",
  );
  mirror(() => {
    fill("M285 -239 A373 373 0 0 1 285 239 Q370 0 285 -239Z", 0.84);
    fill("M424 0L441 -12L458 0L441 12Z");
    line("M478 0H620", 0.48);
  });
}

function filigree({ line, fill, repeat, mirror }: Drawing) {
  // Stepped wings follow the bevels of the central stone.
  repeat(2, () =>
    mirror(() => {
      line("M0 -358L237 0 M0 -302L197 0", 0.91, 4);
      fill("M0 -252L158 0L122 0Z", 0.85);
      line("M0 -179L107 0", 0.67, 3);
      line("M86 -275L256 -19H608L647 0", 0.81, 4);
      line("M173 -232L292 -52H508L556 -100H625", 0.72);
      line("M250 -189L319 -85H440L516 -161H574", 0.76);
      fill("M326 -153L350 -117H422L526 -221L408 -139H360Z", 0.9);
      line("M383 -169L474 -235", 0.56);
    }),
  );
  fill("M0 -119L70 0L0 119L-70 0Z M0 -69L39 0L0 69L-39 0Z");
  mirror(() => fill("M276 0L471 -6L581 0L471 6Z M653 0L671 -11L689 0L671 11Z"));
}

function compass({ repeat, line, fill, mirror }: Drawing) {
  // Detached scales leave the long bearings clear.
  repeat(4, () => {
    line("M78 -247 A259 259 0 0 1 247 -78", 0.8, 4);
    line("M94 -278 A293.46 293.46 0 0 1 278 -94", 0.51);
    fill("M201 -201L216 -229L244 -244L229 -216Z");
  });
  repeat(32, (i) => {
    const step = i % 8;
    if (step > 1 && step < 7)
      line(
        step === 4 ? "M0 -305V-224" : "M0 -280V-260",
        0.88,
        step === 4 ? 5 : 3,
      );
  });
  repeat(8, (i) => {
    const tip = i % 2 === 1 ? 211 : 347;
    const width = i % 2 === 0 ? 35 : 19;
    line(`M0 -${tip}L${width} -77L0 -49L-${width} -77Z`, 0.93, 3);
    fill(`M0 -${tip - 25}L${width - 8} -82L0 -99L-${width - 8} -82Z`, 0.85);
  });
  fill("M0 -32L32 0L0 32L-32 0Z");
  mirror(() => {
    line("M311 -59L377 0L311 59 M353 -59L419 0L353 59", 0.86, 4);
    fill("M437 0L470 -12L614 0L470 12Z M631 0L645 -11L659 0L645 11Z");
  });
}

function lunar({ ring, repeat, fill, line, mirror }: Drawing) {
  ring(349, 0.54);
  ring(265, 0.72);
  repeat(24, (i) => {
    if (i % 3 === 0) fill("M0 -332L10 -307L0 -282L-10 -307Z");
    else line("M-8 -320L0 -299L8 -320 M0 -299V-290", 0.86, 4);
  });
  ring(152, 0.55);
  // A full moon flanked by a waxing and waning crescent.
  fill("M0 -98 A98 98 0 1 1 0 98 A98 98 0 1 1 0 -98Z", 0.85);
  mirror(() => {
    fill("M409 -89 A93 93 0 0 1 409 89 Q503 0 409 -89Z", 0.86);
    line("M559 0H651", 0.53);
  });
}

function spellweaver({ line, fill, repeat, mirror }: Drawing) {
  const ice = "#a1eaff";
  // Two threads fold through one another around the central spark.
  repeat(4, () => {
    const loop =
      "M-124 -124 C-49 -180 -104 -255 0 -351 C104 -255 49 -180 124 -124";
    line(loop, 0.28, 17, "#479fff");
    line(loop, 0.98, 6, ice);
    fill("M0 -302L22 -250L0 -198L-22 -250Z", 0.96, ice);
  });
  const thread = "M0 -142 C176 -142 114 -258 251 -251 C258 -114 142 -176 142 0";
  repeat(4, () => line(thread, 1, 18, "#142959"));
  repeat(4, () => {
    line(thread, 0.97, 6);
    const inlay = "M124 -124Q212 -139 223 -223Q139 -212 124 -124Z";
    line(inlay, 1, 13, "#142959");
    line(inlay, 0.9, 3);
    fill("M153 -153L166 -183L195 -195L183 -166Z");
  });
  fill(
    "M0 -111Q13 -13 104 0Q13 13 0 111Q-13 13 -104 0Q-13 -13 0 -111Z M0 -51L26 0L0 51L-26 0Z",
    1,
    ice,
  );
  mirror(() => {
    line("M413 0H579 M360 -53L413 0L360 53", 0.78);
    fill("M442 0L492 -14L542 0L492 14Z M599 0L614 -12L629 0L614 12Z");
  });
}

function celestial({ ring, repeat, fill }: Drawing) {
  ring(343, 0.47);
  for (const tilt of [-0.31, 0.31]) ring(582, 0.65, 3, 147, tilt);
  repeat(4, () => {
    fill("M0 -237L26 -44L0 -22L-26 -44Z", 0.97);
    fill("M47 -24L122 -122L24 -47L16 -16Z", 0.9);
  });
  repeat(2, () => fill("M-15 -343L0 -358L15 -343L0 -328Z"));
}

function sovereign({ repeat, fill, line }: Drawing) {
  // Splay the rays across the wide velvet field, with longer gilded tips
  // on every fourth ray. Leave open space around the crown.
  const count = 48;
  repeat(count, (i) => {
    const angle = (2 * Math.PI * i) / count;
    const radius = (x: number, y: number) =>
      1 / Math.hypot(Math.sin(angle) / x, Math.cos(angle) / y);
    const start = radius(215, 155);
    const end = radius(657, 391);
    if (i % 4 === 0) {
      fill(`M0 -${start}L9 -${start + 36}L0 -${end - 54}L-9 -${start + 36}Z`);
      fill(`M0 -${end}l13 19l-13 19l-13 -19Z`);
    } else if (i % 2 === 0) {
      fill(
        `M0 -${start + 9}L5 -${start + 47}L0 -${end * 0.92}L-5 -${start + 47}Z`,
        0.79,
      );
    } else {
      line(`M0 -${start + 37}V-${end * 0.71}`, 0.65, 3);
    }
  });
  fill(
    "M-164 -63L-98 -6L-84 -85L-39 -31L0 -116L39 -31L84 -85L98 -6L164 -63L130 58H-130Z M0 -36L19 0L0 36L-19 0Z",
  );
  line("M-125 84H125", 0.95, 9);
}

const prints: ReadonlyMap<string, Print> = new Map<string, Print>([
  [
    "patreon-01-initiate-playmat",
    { ground: "#23304b", rim: "#0d1422", foil: "#e7bf7b", draw: compass },
  ],
  [
    "patreon-02-adept-playmat",
    { ground: "#104653", rim: "#081a26", foil: "#c3e6ec", draw: lunar },
  ],
  [
    "patreon-03-mage-playmat",
    { ground: "#1a3371", rim: "#080f26", foil: "#efcc8c", draw: spellweaver },
  ],
  [
    "patreon-04-archmage-playmat",
    { ground: "#311d55", rim: "#120c24", foil: "#f1dbb5", draw: celestial },
  ],
  [
    "patreon-05-benefactor-playmat",
    { ground: "#521029", rim: "#1b050f", foil: "#efc36c", draw: sovereign },
  ],
  [
    "store-playmat-moonlit-atelier-playmat",
    { ground: "#212e4e", rim: "#0a1121", foil: "#f5e9d4", draw: moonlit },
  ],
  [
    "store-playmat-obsidian-gold-filigree-mat",
    { ground: "#111218", rim: "#040508", foil: "#eaca82", draw: filigree },
  ],
]);

export function hasCollectorPrint(slug: string): boolean {
  return prints.has(slug);
}

export function paintCollectorPlaymat(
  ctx: CanvasRenderingContext2D,
  w: number,
  h: number,
  slug: string,
): boolean {
  const print = prints.get(slug);
  if (!print) return false;
  ctx.save();
  ctx.scale(w / 1600, h / 1000);
  ctx.translate(800, 500);
  ctx.lineJoin = "round";
  ctx.lineCap = "round";
  const field = ctx.createRadialGradient(0, 0, 0, 0, 0, 910);
  field.addColorStop(0, print.ground);
  field.addColorStop(1, print.rim);
  ctx.fillStyle = field;
  ctx.fillRect(-800, -500, 1600, 1000);
  const d = drawing(ctx, print.foil);
  d.line("M-744 -440H744V440H-744Z", 0.64, 3);
  d.mirror(() => {
    d.line("M605 -419H686L723 -382V-301 M605 419H686L723 382V301", 0.58, 3);
    d.fill(
      "M701 -407L710 -416L719 -407L710 -398Z M701 407L710 416L719 407L710 398Z",
      0.87,
    );
  });
  print.draw(d);
  ctx.restore();
  return true;
}
