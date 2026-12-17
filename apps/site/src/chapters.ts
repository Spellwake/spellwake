import { renderModels } from "./hand";

export const clamp = (v: number) => Math.max(0, Math.min(v, 1));
export const mix = (a: number, b: number, t: number) => a + (b - a) * t;
export function ease(a: number, b: number, v: number) {
  const t = clamp((v - a) / (b - a));
  return t * t * (3 - 2 * t);
}
export const select = <T extends HTMLElement = HTMLElement>(s: string) => document.querySelector<T>(s)!;
export const all = (s: string) => Array.from(document.querySelectorAll<HTMLElement>(s));
function visible(el: HTMLElement, opacity: number, interactive = true) {
  const on = opacity > 0.001;
  el.style.opacity = String(opacity);
  el.style.visibility = on ? "visible" : "hidden";
  const inert = !on || !interactive;
  if (el.inert !== inert) el.inert = inert;
}
export function chapterStage() {
  const land = all(".land"),
    art = land.map((layer) => layer.querySelector("img")),
    titles = all(".copy"),
    end = select(".end");
  const fan = select("#fan");
  const ranks = select("#ranks");
  const rankCredits = select(".portrait-credits");
  const scenery = select("#scenery");
  const footer = select("footer");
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
    const deckVisible =
      (burnReveal ? ease(0.13, 0.38, p) : ease(0.32, 0.76, p)) * (1 - ease(2.22, 2.74, p));
    const open = p > 0.82 && p < 1.14;
    visible(fan, deckVisible, open);
    const rankVis = ease(2.26, 2.72, p) * (1 - ease(3.17, 3.67, p));
    visible(ranks, rankVis);
    // The seals settle at 2.94 and start leaving at 3.07.
    const moving = p < 2.94 || p > 3.07;
    if (rankCredits.inert !== moving) rankCredits.inert = moving;
    if (deckVisible > 0 || rankVis > 0) {
      renderModels({
        w,
        h,
        time,
        px: px * amt,
        py: py * amt,
        reduced,
        portrait,
        open,
        bind,
        cards: deckVisible > 0,
        ranks: rankVis > 0,
        flight: amt * (1 - ease(burnReveal ? 0.11 : 0.35, 0.94, p)),
        depart: amt * ease(2.05, 2.96, p),
        tucked: portrait && burnReveal ? 1 - ease(0.5, 0.94, p) : 0,
        gather: amt * ease(0.05, 0.48, bind) * (1 - ease(0.57, 0.94, bind)),
        appear: reduced ? 1 : ease(2.24, 2.94, p),
        leave: amt * ease(3.07, 3.79, p),
      });
    } else renderModels(null);
    return finish;
  };
}
