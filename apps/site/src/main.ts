import { select, all, ease, clamp, chapterStage } from "./chapters";
import { createRenderer, SWEEP } from "./render";
import { ambience } from "./sound";
import { etchCard } from "./etching";

const film = select<HTMLVideoElement>("#film");
const mark = select<HTMLImageElement>("#static-mark");
const canvas = select<HTMLCanvasElement>("#weave");
const still = new Image();
still.src = film.poster;
const menu = select<HTMLDialogElement>("dialog");
const advance = select("#advance");
const filmLight = select("#film-light");
const pause = select("#pause");
const sound = select("#sound");
const progress = all("[data-jump]");
const reduced = matchMedia("(prefers-reduced-motion: reduce)");
const stage = chapterStage();
const audio = ambience();
const chrome = select(".interface");
const world = select("#world");
const skipButton = select("#skip");
history.scrollRestoration = "manual";
const controls = ["Scroll", "Build", "Compete", "Enter", "Back to top"];
const pointer = new Float32Array(18);
let engine: ReturnType<typeof createRenderer> | undefined;
let clockTime = 0;
let time = reduced.matches ? SWEEP : 0;
let paused = reduced.matches;
let ready = false,
  dirty = true,
  held = false,
  blocked = false;
let last = performance.now();
let active = -1;
let target = 0,
  p = 0;
let x = 0,
  y = 0,
  px = 0,
  py = 0,
  lastMove = -5000,
  intensity = 0;
let touching = false;
let displayed = false;
let restarting = false;
const height = () => Math.max(1, document.documentElement.scrollHeight - innerHeight);
const stopped = () => paused || menu.open || document.hidden;
const skip = () => {
  time = SWEEP;
  dirty = true;
};
function scroll() {
  if (restarting) return;
  target = clamp(scrollY / height()) * 4;
  if (target > 0 && time < SWEEP) skip();
  dirty = true;
}
function jump(i: number) {
  if (menu.open) menu.close();
  if (i === 0) {
    // An interrupted smooth scroll can deliver one last offset before paint.
    // Pin the opening for that frame without filtering small trackpad motions.
    restarting = true;
    scrollTo({ top: 0, behavior: "instant" });
    requestAnimationFrame(() => {
      if (restarting && scrollY !== 0) scrollTo({ top: 0, behavior: "instant" });
      restarting = false;
    });
    p = target = 0;
    clockTime = time = 0;
    lastMove = -5000;
    intensity = 0;
    held = false;
    pointer.fill(0);
    film.pause();
    film.currentTime = 0;
    blocked = false;
    paused = false;
    if ((!engine && ready) || reduced.matches) skip();
    updatePause();
  } else {
    restarting = false;
    skip();
    scrollTo({ top: (i * height()) / 4, behavior: reduced.matches || paused ? "instant" : "smooth" });
  }
  dirty = true;
}
function updatePause() {
  const off = paused || blocked;
  pause.classList.toggle("off", off);
  pause.title = off ? "Resume motion" : "Pause motion";
  pause.setAttribute("aria-label", pause.title);
  audio.hold(stopped());
  dirty = true;
}
function togglePause() {
  paused = blocked ? false : !paused;
  blocked = false;
  updatePause();
  updateFilm();
}
function updateFilm() {
  const play = time >= 7.91 && p < 0.08 && !stopped() && !blocked;
  if (play && film.paused && !film.error) {
    film.play().catch((err) => {
      if (err.name !== "AbortError" && time >= 7.91) {
        blocked = true;
        updatePause();
      }
    });
  } else if (!play && !film.paused) film.pause();
}
function updateControls() {
  const chapter = Math.round(p);
  const visibility = paused || menu.open ? 1 : ease(6.49, 7.11, time);
  chrome.style.opacity = String(visibility);
  chrome.style.visibility = visibility > 0 ? "visible" : "hidden";
  const inactive = visibility < 0.55;
  if (chrome.inert !== inactive) chrome.inert = inactive;
  world.style.opacity = String(ease(0.38, 0.94, time));
  const finished = time >= SWEEP;
  if (skipButton.hidden !== finished) skipButton.hidden = finished;
  const value = time < 6.49 ? -1 : chapter;
  if (active === value) return;
  if (chapter > 0 && active >= 0) audio.accent([146.83, 329.63, 220, 164.81, 293.66][chapter], 2);
  active = value;
  for (const el of progress)
    if (el.closest("nav")) el.setAttribute("aria-current", String(Number(el.dataset.jump) === chapter));
  select("#advance span").textContent = value === -1 ? "Skip intro" : controls[chapter];
  select("#advance b").textContent = chapter === 4 ? "↑" : "↓";
}
function pointerInput(e: PointerEvent) {
  if (e.target instanceof Element && e.target.closest("a,button,dialog")) return;
  x = (e.clientX - innerWidth * 0.5) / innerHeight;
  y = e.clientY / innerHeight - 0.5;
  if (intensity < 0.001)
    for (let i = 0; i < 18; i += 3) {
      pointer[i] = x;
      pointer[i + 1] = y;
    }
  touching = e.pointerType === "touch";
  lastMove = performance.now();
  if (!reduced.matches) dirty = true;
}
addEventListener("pointermove", pointerInput, { passive: true });
addEventListener(
  "pointerdown",
  (e) => {
    if (e.target instanceof Element && e.target.closest("a,button,dialog")) return;
    pointerInput(e);
    held = true;
  },
  { passive: true },
);
addEventListener("pointerup", () => {
  held = false;
});
addEventListener("pointercancel", () => {
  held = false;
});
document.addEventListener("pointerleave", (event) => {
  held = false;
  // A tap can dispatch leave before the next animation frame. Keep its trail
  // for one decay cycle, even after the finger lifts.
  if (event.pointerType !== "touch") lastMove = -5000;
});
function wake(dt: number, now: number) {
  const recent = now - lastMove;
  const lingering = !touching && (time < 5.36 || p > 3.1) && lastMove >= 0 ? 0.35 : 0;
  const strength =
    (held ? 1.32 : Math.max(lingering, 1 - ease(250, 1320, recent))) * (reduced.matches ? 0 : 1);
  intensity += (strength - intensity) * (1 - Math.exp(-dt * 16));
  for (let i = 5; i > 0; i--) {
    const n = i * 3;
    for (let j = 0; j < 2; j++)
      pointer[n + j] += (pointer[n + j - 3] - pointer[n + j]) * (1 - Math.exp(-dt * 30));
    pointer[n + 2] = pointer[n - 1] * 0.84;
  }
  const mix = 1 - Math.exp(-dt * 8);
  px += ((recent > 2300 ? 0 : (x * innerHeight) / innerWidth) - px) * mix;
  py += ((recent > 2300 ? 0 : y) - py) * mix;
  pointer[0] = x;
  pointer[1] = y;
  pointer[2] = intensity;
}
function configure() {
  dirty = true;
  engine?.resize();
  scroll();
}
addEventListener("resize", configure);
addEventListener("scroll", scroll, { passive: true });
addEventListener("pageshow", () => {
  last = performance.now();
  configure();
});
document.addEventListener("visibilitychange", () => {
  last = performance.now();
  updateFilm();
  updatePause();
});
addEventListener("pagehide", (e) => {
  if (!e.persisted) audio.close();
});
reduced.addEventListener("change", () => {
  paused = reduced.matches;
  if (paused) skip();
  updatePause();
});
skipButton.addEventListener("click", () => {
  skip();
  updateFilm();
  updateControls();
  select(".brand").focus({ preventScroll: true });
});
pause.addEventListener("click", togglePause);
advance.addEventListener("click", () => {
  if (time < 6.49) {
    skip();
    updateFilm();
  } else jump((Math.round(p) + 1) % 5);
});
for (const el of progress) el.addEventListener("click", () => jump(Number(el.dataset.jump)));
sound.addEventListener("click", async () => {
  const enabled = await audio.toggle();
  sound.setAttribute("aria-pressed", String(enabled));
  select("#sound-label").textContent = enabled ? "Sound on" : "Sound off";
  if (enabled) {
    audio.hold(stopped());
    audio.accent(293.66, 3);
  }
});
select("#menu").addEventListener("click", () => {
  menu.showModal();
  updateFilm();
  updatePause();
});
menu.addEventListener("close", () => {
  last = performance.now();
  updatePause();
  updateFilm();
});
select(".close").addEventListener("click", () => menu.close());
menu.addEventListener("click", (e) => {
  if (e.clientX > menu.getBoundingClientRect().right) menu.close();
});
addEventListener("keydown", (e) => {
  if (menu.open || e.ctrlKey || e.metaKey || e.altKey) return;
  if (e.key === "Escape" && time < SWEEP) {
    skip();
    return;
  }
  if (e.code === "Space" && e.target === document.body) {
    e.preventDefault();
    togglePause();
  }
  if (e.key === "ArrowRight" || e.key === "ArrowLeft") {
    e.preventDefault();
    jump(Math.min(4, Math.max(0, Math.round(p) + (e.key === "ArrowRight" ? 1 : -1))));
  }
});
function fallback() {
  engine = undefined;
  canvas.style.visibility = "hidden";
  skip();
}
canvas.addEventListener("webglcontextlost", (e) => {
  e.preventDefault();
  fallback();
});
canvas.addEventListener("webglcontextrestored", () => void initRenderer());
async function initRenderer() {
  try {
    await Promise.all([mark.decode(), still.decode()]);
    engine = createRenderer(canvas, mark, still, film);
    canvas.style.visibility = "";
  } catch (err) {
    console.warn("Using flat playback.", err);
    fallback();
  }
  ready = true;
  dirty = true;
  last = performance.now();
}
function animate(now: number) {
  requestAnimationFrame(animate);
  const dt = Math.max(0, Math.min(0.068, (now - last) / 1000));
  last = now;
  if (!ready || document.hidden) return;
  const resting = stopped();
  const movement = Math.abs(target - p);
  if (!dirty && movement === 0 && (resting || (time === SWEEP && p === 0 && !displayed))) return;
  p = movement < 0.0003 || reduced.matches || resting ? target : p + (target - p) * (1 - Math.exp(-dt * 10));
  if (!resting) {
    clockTime += dt;
    const before = time;
    time = Math.min(SWEEP, time + dt);
    if (before < 3.67 && time >= 3.67) audio.accent(220, 2.3);
    if (before < 4.98 && time >= 4.98) audio.accent(55, 3.1);
    wake(dt, now);
  }
  updateControls();
  updateFilm();
  const finish = stage(p, clockTime, px, py, reduced.matches);
  const useGL = engine && !reduced.matches;
  const opacity = useGL ? (p === 0 && time >= SWEEP ? 1 : 0) : 1 - ease(0.03, 0.84, p);
  film.style.opacity = String(opacity);
  filmLight.style.opacity = String(0.38 * ease(7.12, 8.13, time) * (1 - ease(0, 0.28, p)));
  mark.style.opacity = String(useGL ? 0 : finish);
  const shouldDraw =
    !!useGL &&
    ((p === 0 && time > 0.38 && (time < SWEEP || intensity > 0.002 || pointer[17] > 0.002)) ||
      (p > 0 && p < 0.95) ||
      finish > 0 ||
      (p > 2.12 && p < 2.88));
  if (shouldDraw !== displayed) {
    displayed = shouldDraw;
    canvas.style.display = displayed ? "block" : "none";
  }
  if (shouldDraw)
    try {
      engine!.draw({ time, clockTime, chapter: p, finish, pointer });
    } catch (err) {
      console.warn("Playing the native video.", err);
      fallback();
      return;
    }
  dirty = false;
}
scroll();
updatePause();
updateControls();
if (!reduced.matches) void etchCard(select<HTMLCanvasElement>("#etching"));
void initRenderer();
requestAnimationFrame(animate);
