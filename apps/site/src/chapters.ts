export const clamp = (v: number) => Math.max(0, Math.min(v, 1));
export const mix = (a: number, b: number, t: number) => a + (b - a) * t;
export function ease(a: number, b: number, v: number) {
  const t = clamp((v - a) / (b - a));
  return t * t * (3 - 2 * t);
}
export const select = <T extends HTMLElement = HTMLElement>(s: string) => document.querySelector<T>(s)!;
export const all = (s: string) => Array.from(document.querySelectorAll<HTMLElement>(s));
function visible(el: HTMLElement, opacity: number) {
  const on = opacity > 0.001;
  el.style.opacity = String(opacity);
  el.style.visibility = on ? "visible" : "hidden";
  if (el.inert === on) el.inert = !on;
}
export function chapterStage() {
  const land = all(".land"),
    art = land.map((layer) => layer.querySelector("img")),
    titles = all(".copy"),
    end = select(".end");
  const fan = select("#fan"),
    cards = all(".card");
  const etching = select("#etching");
  const ranks = select("#ranks"),
    seals = all(".seal");
  const scenery = select("#scenery");
  const footer = select("footer");
  // A shallow stack forms under the same seven cards as they close.
  const block = document.createElement("div");
  block.className = "block";
  fan.insertBefore(block, cards[0]);
  return (p: number, time: number, px: number, py: number, reduced: boolean, burnReveal: boolean) => {
    const w = innerWidth,
      h = innerHeight,
      portrait = w <= h;
    const amt = reduced ? 0 : 1;
    const collect = ease(0.14, 0.92, p);
    const bind = ease(1.1, 1.92, p);
    const duel = ease(2.06, 2.88, p);
    const finish = ease(3.13, 3.9, p);
    const focus = 1 - finish;
    const ink = ease(1.37, 1.62, p) * (1 - ease(2.34, 2.6, p));
    document.body.classList.toggle("light", ink > 0.55);
    document.body.style.setProperty("--shade", String(0.84 - 0.69 * ink));
    // The rising edge reaches the controls well before the center of the scene.
    const footerInk = ease(1.32, 1.5, p) * (1 - ease(2.18, 2.34, p));
    footer.style.setProperty("--footer-ink", footerInk * 100 + "%");
    // Two moving edges pass through the deck. The foreground never detaches
    // from the table while one painting is replaced by the next.
    visible(scenery, focus * ease(0, burnReveal ? 0.135 : 0.3, p));
    for (let i = 0; i < 3; i++) {
      const progress = i === 0 ? collect : i === 1 ? bind : duel;
      const next = i === 0 ? bind : i === 1 ? duel : finish;
      const cut = amt ? 1 - progress : 0;
      const y = 116 * cut - 8;
      land[i].style.clipPath =
        i === 0 || !amt || progress === 1
          ? "none"
          : `polygon(0 ${y + 7}%,40% ${y + 1}%,42% ${y - 1}%,100% ${y - 7}%,100% 100%,0 100%)`;
      // Hold the previous painting behind the incoming edge as it fades in.
      land[i].style.opacity = String(i === 0 ? 1 : amt ? ease(0.04, 0.32, progress) : progress);
      land[i].style.visibility = (i === 0 || progress > 0) && next < 1 ? "visible" : "hidden";
      const image = art[i];
      if (image) {
        const wave = amt * (Math.sin(time * 0.32 + i) * 0.65 + py * 1.3);
        image.style.transform = `translate3d(${px * amt * 1.4}%,${wave + amt * ((1 - progress) * 13 - next * 14)}%,0) scale(${1.06 + amt * (1 - progress) * 0.38 + next * 0.36 * amt})`;
      }
      const title = titles[i],
        entry = i === 0 && burnReveal ? ease(0.135, 0.44, p) : ease(i + 0.44, i + 0.94, p),
        exit = ease(i + 1.09, i + 1.5, p);
      visible(title, entry * (1 - exit));
      title.style.transform = `translateY(${-50 + amt * ((1 - entry) * 57 - exit * 66)}%)`;
    }
    visible(end, ease(0.48, 1, finish));
    end.style.transform = `translateY(${(1 - finish) * 32 * amt}%)`;
    const deckVisible = (burnReveal ? ease(0.13, 0.38, p) : ease(0.32, 0.76, p)) * (1 - ease(2.22, 2.74, p));
    visible(fan, deckVisible);
    if (deckVisible > 0) {
      const cardWidth = portrait ? Math.min(0.33 * w, 0.195 * h) : Math.min(0.182 * w, 0.33 * h);
      const anchorX = portrait ? 0 : mix(0.185, -0.21, bind) * w;
      const anchorY = portrait ? -0.18 * h : 0;
      const flight = amt * (1 - ease(burnReveal ? 0.11 : 0.35, 0.94, p));
      const depart = amt * ease(2.05, 2.96, p);
      const lift = amt * (Math.sin(time * 0.79) * h * 0.008 + py * 8);
      const tucked = portrait && burnReveal ? 1 - ease(0.5, 0.94, p) : 0;
      const offsetY =
        anchorY + lift + h * (flight * (portrait ? 0.17 : 0.36) - tucked * 0.065 - depart * 0.81);
      const rotation = amt * px * 9;
      const pitch = amt * (py * -8 + flight * 45 + depart * 75);
      const yaw = amt * mix(-11, 13, bind);
      const base = (s: number) =>
        `translate3d(${anchorX}px,${offsetY}px,0px) translate(-50%,-50%) rotateX(${pitch + bind * 39}deg) rotateY(${yaw + rotation}deg) rotateZ(${s}deg)`;
      const scale = mix(portrait ? 0.89 : 0.85, 1.31, bind) * (1 - 0.11 * tucked);
      const gather = amt * ease(0.05, 0.48, bind) * (1 - ease(0.57, 0.94, bind));
      visible(etching, gather * 0.98);
      const twist = amt * (bind * -24 + flight * 102 + depart * 98);
      block.style.transform = base(twist) + ` scale(${scale}) translateZ(-1px)`;
      visible(block, ease(0.66, 1, bind));
      cards.forEach((card, i) => {
        const n = i - 3;
        const spread = (1 - bind) * (1 - flight * 0.9);
        const x = n * cardWidth * (portrait ? 0.249 : 0.291) * spread;
        const y = (n * n * 0.051 - 0.25) * cardWidth * spread;
        const z = (i - 6) * cardWidth * 0.014;
        const lead = i === cards.length - 1 ? gather : 0;
        card.style.transform =
          base(twist) +
          ` translate3d(${x * (1 - lead)}px,${y * (1 - lead)}px,${z + lead * cardWidth * 0.45}px) rotateZ(${n * 10.9 * spread * (1 - lead)}deg) scale(${scale + lead * 0.36})`;
        card.style.setProperty(
          "--gleam",
          `${60 + rotation * 5 + n * 7 + Math.cos(time * 0.59) * 18 * amt - 100 * bind * (1 - bind)}%`,
        );
      });
    }
    const rankVis = ease(2.26, 2.72, p) * (1 - ease(3.17, 3.67, p));
    visible(ranks, rankVis);
    if (rankVis > 0) {
      const appear = ease(2.24, 2.94, p),
        leave = ease(3.07, 3.79, p);
      const x = portrait ? 0 : w * 0.218,
        y = portrait ? -h * 0.169 : 0;
      const width = Math.min((portrait ? 0.58 : 0.3) * w, (portrait ? 0.32 : 0.5) * h);
      seals.forEach((seal, i) => {
        const sign = [-1, 1, 0][i];
        const behind = i !== 2,
          offset = sign * width * (portrait ? 0.53 : 0.51) * (1 - leave) * (amt ? appear : 1);
        const dy =
          amt * (8 * Math.sin(time * 0.9 + i) + (1 - appear) * h * (0.44 + i * 0.04) - leave * 0.5 * h);
        const turn = amt * (sign * -30 + px * 18 + (1 - appear) * 106 - leave * 115);
        const scale = behind ? 0.57 : 1;
        seal.style.transform = `translate3d(${x + offset}px,${y + dy + (behind ? 0.15 * width : 0)}px,${behind ? -52 : 0}px) translate(-50%,-50%) rotateY(${turn}deg) rotateX(${-py * amt * 14}deg) scale(${scale})`;
      });
    }
    return finish;
  };
}
