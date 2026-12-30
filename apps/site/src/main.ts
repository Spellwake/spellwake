import { select, all, ease, clamp, chapterStage } from "./chapters";
import { createRenderer, openingContext, SWEEP } from "./render";
import { MARK_RELEASE, markLayout } from "./threads";
import { SCROLL_BURN_END } from "./burn";
import { BurnTrail, burnRadius, MarkBursts } from "./trail";
import { ambience } from "./sound";
import { bindBrandMotion } from "./brand";
import { preloadModels } from "./hand";
import { bindDownloads } from "./downloads";

const film = select<HTMLVideoElement>("#film");
const mark = select<HTMLImageElement>("#static-mark");
const canvas = select<HTMLCanvasElement>("#weave");
const still = new Image();
still.src = film.poster;
const menu = select<HTMLDialogElement>("#navigation");
const menuButton = select("#menu");
const policyLink = select<HTMLAnchorElement>("#policy-link");
const drawer = select("#navigation nav");
const tools = select(".tools");
const advance = select("#advance");
const downloadJump = select("#download-jump");
const download = select("#download");
const downloads = select<HTMLDialogElement>("#downloads");
const filmLight = select("#film-light");
const sound = select("#sound");
const progress = all("[data-jump]");
const reduced = matchMedia("(prefers-reduced-motion: reduce)");
const stage = chapterStage();
const audio = ambience((enabled) => {
  sound.setAttribute("aria-pressed", String(enabled));
  sound.title = enabled ? "Turn sound off" : "Turn sound on";
});
const chrome = select(".interface");
const world = select("#world");
const skipButton = select("#skip");
history.scrollRestoration = "manual";
const prompts = all("#advance .prompts span");
let active = -1;
const chapterMargin = 0.04;
const creditList = select(".credits");
const creditTemplate = select<HTMLTemplateElement>("#artist-credit").content.firstElementChild!;
const layers = all(".land");
const paintings = layers.map((layer) => layer.querySelector("img"));
function requestPainting(chapter: number) {
  const image = paintings[chapter - 1];
  if (!image?.dataset.srcset) return;
  image.srcset = image.dataset.srcset;
  delete image.dataset.srcset;
}
const updateCredits = layers.map((layer, i) => {
  const image = paintings[i];
  if (!image) return;
  const artist = image.dataset.artist?.trim();
  const credit = creditTemplate.cloneNode(true) as HTMLElement;
  credit.classList.toggle("on-paper", layer.classList.contains("ink"));
  if (artist && image.dataset.artistUrl) {
    const link = document.createElement("a");
    link.href = image.dataset.artistUrl;
    link.target = "_blank";
    link.rel = "noopener noreferrer";
    link.textContent = artist;
    credit.append(link);
  } else if (artist) credit.append(artist);
  if (artist) creditList.append(credit);
  const update = () => {
    const loaded = image.complete && image.naturalWidth > 0;
    layer.classList.toggle("has-art", loaded);
    credit.setAttribute("aria-hidden", String(active !== i + 1 || !loaded));
  };
  image.addEventListener("load", update);
  image.addEventListener("error", update);
  update();
  return update;
});
// Give the opening animation and video first priority. Decode responsive
// paintings once playback starts (or immediately on reduced motion / jump).
let paintingsRequested = false;
async function preparePaintings() {
  for (const [index, image] of paintings.entries()) {
    if (!image?.dataset.srcset) continue;
    requestPainting(index + 1);
    await image.decode().catch(() => {});
  }
}
function queuePaintings() {
  if (paintingsRequested) return;
  paintingsRequested = true;
  if (film.readyState >= film.HAVE_CURRENT_DATA || film.error) void preparePaintings();
  else {
    film.addEventListener("loadeddata", preparePaintings, { once: true });
    film.addEventListener("error", preparePaintings, { once: true });
  }
}
const brand = select(".brand");
const brandModule = chrome.dataset.brandModule!;
for (const host of all(".brand-mark")) bindBrandMotion(host, reduced, brandModule);
const pointer = new Float32Array(18);
const markPress = new MarkBursts();
const trail = new BurnTrail();
let engine: ReturnType<typeof createRenderer> | undefined;
let modelsRequested = false;
let playbackStarted = -1;
let clockTime = 0;
let time = reduced.matches ? SWEEP : 0;
let paused = reduced.matches;
let ready = false,
  dirty = true,
  blocked = false;
let last = performance.now();
let target = 0,
  p = 0;
let pendingChapter: number | undefined;
let x = 0,
  y = 0,
  px = 0,
  py = 0,
  lastMove = -5000,
  intensity = 0;
let touching = false;
let presentation: "hidden" | "playback" | "effect" = "hidden";
const height = () => Math.max(1, document.documentElement.scrollHeight - innerHeight);
let policyOpen = false;
const overlayOpen = () => menu.open || downloads.open || policyOpen;
const stopped = () => paused || overlayOpen() || document.hidden;
const markActive = () => (p === 0 && target === 0 && time < MARK_RELEASE) || (p >= 3.8 && target >= 3.8);
const INTRO_SKIP_THRESHOLD = 0.35;
const skip = () => {
  markPress.clear();
  time = SWEEP;
  dirty = true;
};
function scroll() {
  const next = clamp(scrollY / height()) * 4;
  requestPainting(Math.floor(next));
  requestPainting(Math.ceil(next));
  if (time < SWEEP) {
    if (next < INTRO_SKIP_THRESHOLD) {
      target = 0;
      dirty = true;
      return;
    }
    skip();
  }
  target = next;
  if (target > 0) trail.release();
  if (!markActive()) markPress.clear();
  dirty = true;
}
function seekChapter(i: number) {
  // Move the scrollbar and the renderer together. Only manual scrolling
  // should interpolate the scenes and play the intervening chapter accents.
  trail.clear();
  markPress.clear();
  scrollTo({ top: (i * height()) / 4, behavior: "instant" });
  p = target = i;
}
function jump(i: number, showDownloads = false) {
  requestPainting(i);
  pendingChapter = i;
  const show = () => {
    // A skipped view transition still runs its update callback.
    if (pendingChapter !== i) return;
    pendingChapter = undefined;
    seekChapter(i);
    skip();
    // Paint the destination in the same update as the view transition snapshot.
    renderScene();
  };
  if (menu.open) {
    // The drawer's exit already provides the transition.
    show();
    void closeNavigation(showDownloads ? openDownloads : undefined);
  } else if (showDownloads) {
    show();
    openDownloads();
  } else if (!reduced.matches && !paused && active !== i && document.startViewTransition) {
    void document.startViewTransition(show).ready.catch((error) => {
      if (error.name !== "AbortError") throw error;
    });
  } else {
    show();
  }
}
brand.addEventListener("click", () => {
  pendingChapter = undefined;
  seekChapter(0);
  clockTime = time = 0;
  lastMove = -5000;
  intensity = 0;
  pointer.fill(0);
  film.pause();
  film.currentTime = 0;
  blocked = false;
  paused = reduced.matches;
  if ((!engine && ready) || reduced.matches) skip();
  updatePause();
  if (ready) renderScene();
});
function updatePause() {
  if (blocked || stopped()) trail.clear();
  if (stopped()) markPress.clear();
  audio.hold(overlayOpen() || document.hidden);
  dirty = true;
}
function togglePause() {
  paused = blocked ? false : !paused;
  blocked = false;
  updatePause();
  updateFilm();
}
function updateFilm() {
  const cutoff = engine && !reduced.matches ? SCROLL_BURN_END : 0.08;
  const play = time >= 7.91 && p < cutoff && !stopped() && !blocked;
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
  // A few pixels of trackpad bounce at a midpoint shouldn't replay a chapter change.
  const chapter = active >= 0 && Math.abs(p - active) < 0.5 + chapterMargin ? active : Math.round(p);
  const visibility = paused || overlayOpen() ? 1 : ease(6.49, 7.11, time);
  chrome.style.opacity = String(visibility);
  chrome.style.visibility = visibility > 0 ? "visible" : "hidden";
  const inactive = visibility < 0.55;
  if (chrome.inert !== inactive) chrome.inert = inactive;
  world.style.opacity = String(ease(0.38, 0.94, time));
  const finished = time >= SWEEP;
  if (skipButton.hidden !== finished) skipButton.hidden = finished;
  // Fade with the artwork in either direction. Change names at zero opacity.
  const creditOpacity = reduced.matches ? 1 : 1 - ease(0.17, 0.5 - chapterMargin, Math.abs(p - chapter));
  creditList.style.opacity = String(creditOpacity);
  const creditsHidden = creditOpacity === 0;
  if (creditList.inert !== creditsHidden) creditList.inert = creditsHidden;
  const value = time < 6.49 ? -1 : chapter;
  if (active === value) return;
  if (chapter > 0 && active >= 0) audio.accent([146.83, 329.63, 220, 164.81, 293.66][chapter], 2);
  active = value;
  if (chapter > 0) requestPainting(chapter + 1);
  for (const el of progress)
    if (el.closest("nav")) el.setAttribute("aria-current", String(Number(el.dataset.jump) === chapter));
  prompts.forEach((prompt, i) => prompt.setAttribute("aria-hidden", String(i !== value + 1)));
  updateCredits.forEach((update) => update?.());
  advance.classList.toggle("back", chapter === 4);
}
function filmInput(e: PointerEvent) {
  const start = e.type === "pointerdown";
  if (!engine || reduced.matches || stopped() || blocked || target !== 0) return;
  if (start ? e.button !== 0 : e.pointerId !== trail.pointerId) return;
  if (!start && !(e.buttons & 1)) {
    trail.release();
    return;
  }
  const aspect = innerWidth / innerHeight;
  const filmHeight = aspect <= 1 ? (aspect * still.naturalHeight) / still.naturalWidth : 1;
  const x = (e.clientX - innerWidth * 0.5) / innerHeight;
  const y = e.clientY / innerHeight - 0.5;
  if (
    Math.abs(y) > filmHeight / 2 ||
    Math.abs(x) > aspect / 2 ||
    (e.target instanceof Element && e.target.closest("a,button,dialog"))
  ) {
    trail.interrupt();
    return;
  }
  if (start) trail.pointerId = e.pointerId;
  trail.move(x, y, clockTime, burnRadius(aspect, filmHeight));
  dirty = true;
}
function pressMark(event: PointerEvent) {
  if (!markActive() || !engine || stopped() || reduced.matches) return;
  const { size, centerY } = markLayout(innerWidth / innerHeight, p);
  if (Math.hypot(x, y - centerY) >= size * 0.6) return;
  markPress.press(event, x, y, clockTime);
}
function pointerInput(e: PointerEvent) {
  if (!e.isPrimary) return;
  if (blocked && e.type === "pointerdown" && e.target === document.body && p === 0) togglePause();
  if (time >= SWEEP && p === 0) return filmInput(e);
  if (e.target instanceof Element && e.target.closest("a,button:not(.card),dialog")) {
    if (p > 3.1) lastMove = -5000;
    if (markPress.pointerId === e.pointerId) markPress.pointerId = null;
    return;
  }
  x = (e.clientX - innerWidth * 0.5) / innerHeight;
  y = e.clientY / innerHeight - 0.5;
  if (intensity < 0.001)
    for (let i = 0; i < 18; i += 3) {
      pointer[i] = x;
      pointer[i + 1] = y;
    }
  if (e.type === "pointerdown" && e.button === 0) {
    pressMark(e);
  } else if (markPress.pointerId === e.pointerId && !(e.buttons & 1)) {
    markPress.pointerId = null;
  }
  touching = e.pointerType === "touch";
  lastMove = performance.now();
  if (!reduced.matches) dirty = true;
}
addEventListener("pointermove", pointerInput, { passive: true });
addEventListener("pointerdown", pointerInput, { passive: true });
function releasePointer(e: PointerEvent) {
  if (e.pointerId === trail.pointerId) trail.release();
  if (e.pointerId === markPress.pointerId) markPress.pointerId = null;
}
addEventListener("pointerup", releasePointer);
addEventListener("pointercancel", releasePointer);
addEventListener("blur", () => {
  trail.release();
  markPress.clear();
});
document.addEventListener("pointerleave", (event) => {
  releasePointer(event);
  // A tap can dispatch leave before the next animation frame. Keep its trail
  // for one decay cycle, even after the finger lifts.
  if (event.pointerType !== "touch") lastMove = -5000;
});
function wake(dt: number, now: number) {
  const recent = now - lastMove;
  if (markPress.pointerId !== null) {
    markPress.hold(x, y, clockTime, markLayout(innerWidth / innerHeight, p).size);
  }
  const lingering = !touching && lastMove >= 0 && markActive() ? 0.8 : 0;
  const strength = reduced.matches ? 0 : Math.max(lingering, 1 - ease(250, 1320, recent));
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
  trail.clear();
  markPress.clear();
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
  if (target === 0 && scrollY > 0) scrollTo({ top: 0, behavior: "instant" });
  skip();
  renderScene();
  brand.focus({ preventScroll: true });
});
const openDownloads = bindDownloads(download, downloads, () => {
  last = performance.now();
  updatePause();
  updateFilm();
});
downloadJump.addEventListener("click", () => jump(4, true));
for (const action of all(".action")) {
  action.addEventListener("pointermove", (event) => {
    const rect = action.getBoundingClientRect();
    action.style.setProperty("--spot-x", event.clientX - rect.left + "px");
    action.style.setProperty("--spot-y", event.clientY - rect.top + "px");
  });
}
advance.addEventListener("click", () => {
  if (time < 6.49) {
    if (target === 0 && scrollY > 0) scrollTo({ top: 0, behavior: "instant" });
    skip();
    updateFilm();
  } else {
    const next = ((pendingChapter ?? active) + 1) % 5;
    jump(next, next === 4);
  }
});
for (const el of progress)
  el.addEventListener("click", () =>
    jump(Number(el.dataset.jump), el.getAttribute("aria-controls") === "downloads"),
  );
sound.addEventListener("click", audio.toggle);
function openNavigation() {
  menuButton.setAttribute("aria-label", "Close navigation");
  // Only the toggle moves into the modal. The drawer slides over Download.
  if (!menu.open) {
    select(".drawer-head").append(menuButton);
    menuButton.autofocus = true;
    menu.showModal();
    menuButton.autofocus = false;
    select(".drawer-items").scrollTop = 0;
    // Establish the offscreen panel and unfolded bars before the opening transition.
    drawer.getBoundingClientRect();
  }
  menuButton.setAttribute("aria-expanded", "true");
  menu.classList.add("shown");
  updateFilm();
  updatePause();
}
type ShowPolicy = typeof import("./policy").showPolicy;
function openPolicy(showPolicy: ShowPolicy) {
  policyOpen = true;
  updatePause();
  updateFilm();
  showPolicy(select("#policy-root"), mark.src, () => {
    policyOpen = false;
    last = performance.now();
    updatePause();
    updateFilm();
  });
}
async function closeNavigation(afterClose?: () => void) {
  if (!menu.classList.contains("shown")) return;
  menuButton.setAttribute("aria-expanded", "false");
  menuButton.setAttribute("aria-label", "Open navigation");
  menu.classList.remove("shown");
  // Wait for the panel, including interrupted transitions, but never delay reduced motion.
  await Promise.allSettled(drawer.getAnimations().map((animation) => animation.finished));
  if (menu.classList.contains("shown")) return;
  menu.close();
  tools.append(menuButton);
  menuButton.focus({ preventScroll: true });
  // Hand off the pause and focus without stacking two dialogs.
  if (afterClose) return afterClose();
  last = performance.now();
  updatePause();
  updateFilm();
}
for (const link of [policyLink, select<HTMLAnchorElement>("#agreement-link")]) {
  link.addEventListener("click", async (event) => {
    // Retain the standalone page for open-in-new-tab and failed module loads.
    if (event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
    event.preventDefault();
    if (link.hasAttribute("aria-busy") || policyOpen) return;
    link.setAttribute("aria-busy", "true");
    const available = () =>
      link === policyLink ? menu.classList.contains("shown") : !menu.open && !link.closest("[inert]");
    try {
      const { showPolicy }: typeof import("./policy") = await import(policyLink.dataset.module!);
      if (!available()) return;
      if (link === policyLink) await closeNavigation(() => openPolicy(showPolicy));
      else openPolicy(showPolicy);
    } catch {
      if (available()) location.assign(link.href);
    } finally {
      link.removeAttribute("aria-busy");
    }
  });
}
menuButton.addEventListener("click", () => {
  if (menu.classList.contains("shown")) void closeNavigation();
  else openNavigation();
});
menu.addEventListener("cancel", (event) => {
  event.preventDefault();
  void closeNavigation();
});
menu.addEventListener("click", (e) => {
  if (e.target === menu && e.clientX < menu.getBoundingClientRect().left) void closeNavigation();
});
addEventListener("keydown", (e) => {
  if (overlayOpen() || e.ctrlKey || e.metaKey || e.altKey) return;
  if (e.key === "Escape" && time < SWEEP) {
    if (target === 0 && scrollY > 0) scrollTo({ top: 0, behavior: "instant" });
    skip();
    renderScene();
    return;
  }
  if (e.code === "Space" && e.target === document.body) {
    e.preventDefault();
    togglePause();
  }
  if (e.key === "ArrowRight" || e.key === "ArrowLeft") {
    e.preventDefault();
    const current = Math.max(0, pendingChapter ?? active);
    jump(e.key === "ArrowRight" ? Math.min(4, current + 1) : Math.max(0, current - 1));
  }
});
function fallback() {
  trail.clear();
  markPress.clear();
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
    const gl = openingContext(canvas);
    await Promise.all([mark.decode(), still.decode()]);
    engine = createRenderer(gl, mark, still, film);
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
  if (!dirty && movement === 0) {
    if (resting) return;
    if (time === SWEEP && p === 0 && presentation !== "effect") {
      // Advance post-opening model preloading even while the page stays still at chapter 0.
      if (engine && !modelsRequested && playbackStarted >= 0) {
        clockTime += dt;
        if (clockTime - playbackStarted >= 0.25) {
          modelsRequested = true;
          preloadModels(() => {
            dirty = true;
          });
        }
      }
      // Only submit newly decoded video frames while the page is otherwise still.
      if (presentation === "playback" && engine?.hasNewFrame()) drawCanvas(0, null);
      return;
    }
  }
  p =
    movement < 0.0003 || reduced.matches || resting ? target : p + (target - p) * (1 - Math.exp(-dt * 10));
  if (!resting) {
    clockTime += dt;
    const before = time;
    time = Math.min(SWEEP, time + dt);
    if (before < 3.67 && time >= 3.67) audio.accent(220, 2.3);
    if (before < 4.98 && time >= 4.98) audio.accent(55, 3.1);
    if (before < MARK_RELEASE && time >= MARK_RELEASE) markPress.clear();
    if (before < SWEEP && time >= SWEEP && target === 0 && scrollY > 0) {
      scrollTo({ top: 0, behavior: "instant" });
    }
    wake(dt, now);
  }
  renderScene();
}
function renderScene() {
  updateControls();
  updateFilm();
  // Decode responsive chapter artwork once the opening strands are underway.
  if (time >= 2.5 || p > 0) queuePaintings();
  // Keep the opening animation and initial video handoff free of Three.js startup
  // and shader compilation, then warm chapter models before the user scrolls.
  if (p > 0 || time >= SWEEP) {
    if (playbackStarted < 0) playbackStarted = clockTime;
    if (engine && !modelsRequested && p < 3.7 && (p > 0 || reduced.matches || clockTime - playbackStarted >= 0.25)) {
      modelsRequested = true;
      preloadModels(() => {
        dirty = true;
      });
    }
  }
  const useGL = !!engine && !reduced.matches;
  const finish = stage(p, clockTime, px, py, reduced.matches, useGL);
  // Hand off the header shortcut to the real button as the closing scene settles.
  const atChoices = finish > 0.87;
  if (downloadJump.inert !== atChoices) {
    if (atChoices && document.activeElement === downloadJump) download.focus({ preventScroll: true });
    downloadJump.inert = atChoices;
  }
  const atFilm = p === 0 && time >= SWEEP;
  const ignitions =
    useGL && time >= SWEEP && p < SCROLL_BURN_END && trail.active(clockTime) ? trail.samples : null;
  const revealing = useGL && p > 0 && p < SCROLL_BURN_END;
  world.classList.toggle("revealing", revealing);
  if (revealing && innerWidth <= innerHeight) {
    // Hold the scenery behind the top letterbox until the fire reaches it.
    const top = 0.5 * (1 - (innerWidth * still.naturalHeight) / (innerHeight * still.naturalWidth));
    const lift = ease(0.656, SCROLL_BURN_END, p);
    world.style.setProperty("--veil", (top - (top + 0.1) * lift) * 100 + "%");
  }
  // Keep the picture on one surface. A hidden video layer can stay blank when
  // re-exposed after scrolling, even as the decoder continues to deliver frames.
  film.style.opacity = String(useGL ? 0 : 1 - ease(0.03, 0.84, p));
  filmLight.style.opacity = String(0.38 * ease(7.12, 8.13, time) * (1 - ease(0, useGL ? 0.14 : 0.28, p)));
  mark.style.opacity = String(useGL ? 0 : finish);
  const onCanvas = useGL && (revealing || (p === 0 && time > 0.38) || finish > 0 || (p > 2.12 && p < 2.88));
  const next = !onCanvas ? "hidden" : atFilm && !ignitions ? "playback" : "effect";
  if (next !== presentation) {
    presentation = next;
    canvas.dataset.mode = next;
  }
  dirty = false;
  if (onCanvas) drawCanvas(finish, ignitions);
}
function drawCanvas(finish: number, ignitions: Float32Array | null) {
  try {
    engine!.draw({ time, clockTime, chapter: p, finish, pointer, bursts: markPress.samples, ignitions });
  } catch (err) {
    console.warn("Playing the native video.", err);
    fallback();
  }
}
scroll();
updatePause();
audio.restore();
updateControls();
void initRenderer();
requestAnimationFrame(animate);
