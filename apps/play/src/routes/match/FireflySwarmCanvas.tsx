import { useEffect, useRef, type ReactElement } from "react";
import { useAllowsControlMotion } from "@spellwake/ui";

interface Firefly {
  x: number;
  y: number;
  vx: number;
  vy: number;
  depth: number;
  baseRadius: number;
  spriteIndex: number;
  swirlDir: 1 | -1;
  pulsePhase: number;
  pulseSpeed: number;
  wanderPhase: number;
  wanderSpeed: number;
  comfortRadius: number;
}

const SPRITE_SIZE = 64;

const SPRITE_PALETTES: ReadonlyArray<{
  core: string;
  mid: string;
  outer: string;
}> = [
  // Warm champagne lantern gold (primary Spellwake firefly)
  {
    core: "rgba(255, 248, 224, 1)",
    mid: "rgba(235, 200, 128, 0.58)",
    outer: "rgba(212, 166, 87, 0.14)",
  },
  // Burnished warm amber
  {
    core: "rgba(255, 236, 190, 1)",
    mid: "rgba(222, 158, 68, 0.52)",
    outer: "rgba(184, 118, 40, 0.12)",
  },
  // Soft luminous ivory-gold
  {
    core: "rgba(255, 252, 242, 0.96)",
    mid: "rgba(242, 224, 182, 0.46)",
    outer: "rgba(212, 166, 87, 0.10)",
  },
  // Subtle moonlit starlight accent (sparse nocturnal contrast)
  {
    core: "rgba(240, 248, 255, 0.92)",
    mid: "rgba(176, 206, 238, 0.34)",
    outer: "rgba(128, 164, 208, 0.08)",
  },
];

function buildGlowSprites(): HTMLCanvasElement[] {
  return SPRITE_PALETTES.map(({ core, mid, outer }) => {
    const off = document.createElement("canvas");
    off.width = SPRITE_SIZE;
    off.height = SPRITE_SIZE;
    const g = off.getContext("2d");
    if (!g) return off;
    const half = SPRITE_SIZE / 2;
    const grad = g.createRadialGradient(half, half, 0, half, half, half);
    grad.addColorStop(0, core);
    grad.addColorStop(0.16, core);
    grad.addColorStop(0.42, mid);
    grad.addColorStop(0.72, outer);
    grad.addColorStop(1, "rgba(0, 0, 0, 0)");
    g.fillStyle = grad;
    g.fillRect(0, 0, SPRITE_SIZE, SPRITE_SIZE);
    return off;
  });
}

function randomRange(min: number, max: number): number {
  return min + Math.random() * (max - min);
}

function pickSpriteIndex(): number {
  const r = Math.random();
  if (r < 0.48) return 0;
  if (r < 0.76) return 1;
  if (r < 0.91) return 2;
  return 3;
}

function createFireflies(width: number, height: number): Firefly[] {
  const count = width < 680 ? 80 : 155;
  const list: Firefly[] = [];
  for (let i = 0; i < count; i++) {
    const depth = randomRange(0.35, 1.0);
    const angle = randomRange(0, Math.PI * 2);
    const speed = randomRange(0.15, 0.65) * depth;
    list.push({
      x: randomRange(0, width),
      y: randomRange(0, height),
      vx: Math.cos(angle) * speed,
      vy: Math.sin(angle) * speed,
      depth,
      baseRadius: randomRange(1.4, 3.8) * (0.65 + depth * 0.55),
      spriteIndex: pickSpriteIndex(),
      swirlDir: Math.random() < 0.5 ? 1 : -1,
      pulsePhase: randomRange(0, Math.PI * 2),
      pulseSpeed: randomRange(0.55, 1.35),
      wanderPhase: randomRange(0, Math.PI * 2),
      wanderSpeed: randomRange(0.28, 0.72),
      comfortRadius: randomRange(72, 195),
    });
  }
  return list;
}

/**
 * Interactive nocturnal firefly swarm canvas layered behind the Preparing Table
 * loading screen. Fireflies drift lazily across the obsidian night, gently
 * gather and weave around the user's cursor (or the Spellwake emblem at rest),
 * and gracefully ripple outward on click or dense convergence.
 *
 * Halts its animation loop immediately when `active` becomes false or when
 * reduced motion is preferred, costing zero frames during live gameplay.
 */
export function FireflySwarmCanvas({
  active,
  className,
}: {
  active: boolean;
  className?: string | undefined;
}): ReactElement | null {
  const allowsMotion = useAllowsControlMotion();
  const canvasRef = useRef<HTMLCanvasElement | null>(null);

  useEffect(() => {
    if (!active || !allowsMotion) return;
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    const sprites = buildGlowSprites();
    let width = window.innerWidth;
    let height = window.innerHeight;
    let dpr = Math.min(window.devicePixelRatio || 1, 2);

    const resize = () => {
      width = window.innerWidth;
      height = window.innerHeight;
      dpr = Math.min(window.devicePixelRatio || 1, 2);
      canvas.width = Math.round(width * dpr);
      canvas.height = Math.round(height * dpr);
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    };
    resize();

    let fireflies = createFireflies(width, height);

    // At rest, fireflies loosely orbit the Spellwake emblem in the upper center.
    let pointerActive = false;
    const targetAttractor = { x: width * 0.5, y: height * 0.32 };
    const attractor = { x: width * 0.5, y: height * 0.32 };

    const triggerGentleRipple = (originX: number, originY: number, strength = 1) => {
      for (const f of fireflies) {
        const dx = f.x - originX;
        const dy = f.y - originY;
        const dist = Math.hypot(dx, dy) || 1;
        if (dist > 460) continue;
        const falloff = 1 - dist / 460;
        const nx = dx / dist;
        const ny = dy / dist;
        const impulse = (1.6 + falloff * 3.4) * strength * (0.65 + f.depth * 0.5);
        // Add slight angular variance so the ripple fans out organically.
        const jitter = randomRange(-0.45, 0.45);
        const cos = Math.cos(jitter);
        const sin = Math.sin(jitter);
        f.vx += (nx * cos - ny * sin) * impulse;
        f.vy += (nx * sin + ny * cos) * impulse;
      }
    };

    const onPointerMove = (e: PointerEvent) => {
      pointerActive = true;
      targetAttractor.x = e.clientX;
      targetAttractor.y = e.clientY;
    };

    const onPointerLeave = () => {
      pointerActive = false;
      targetAttractor.x = width * 0.5;
      targetAttractor.y = height * 0.32;
    };

    const onPointerDown = (e: PointerEvent) => {
      pointerActive = true;
      targetAttractor.x = e.clientX;
      targetAttractor.y = e.clientY;
      triggerGentleRipple(e.clientX, e.clientY, 1.05);
    };

    const onResize = () => {
      const prevW = width;
      const prevH = height;
      resize();
      if (!pointerActive) {
        targetAttractor.x = width * 0.5;
        targetAttractor.y = height * 0.32;
      }
      if (Math.abs(width - prevW) > 220 || Math.abs(height - prevH) > 220) {
        fireflies = createFireflies(width, height);
      }
    };

    window.addEventListener("pointermove", onPointerMove, { passive: true });
    window.addEventListener("pointerdown", onPointerDown, { passive: true });
    document.addEventListener("mouseleave", onPointerLeave);
    window.addEventListener("resize", onResize);

    let rafId = 0;
    let lastTime = performance.now();
    let crowdCooldown = 0;

    const frame = (now: number) => {
      rafId = requestAnimationFrame(frame);
      if (document.hidden) {
        lastTime = now;
        return;
      }

      const dtSec = Math.min(0.05, (now - lastTime) / 1000);
      const step = dtSec * 60;
      lastTime = now;
      const tSec = now * 0.001;

      if (crowdCooldown > 0) crowdCooldown -= dtSec;

      // Smoothly glide the gravity focus toward the pointer or emblem.
      const followEase = 1 - Math.pow(0.91, step);
      attractor.x += (targetAttractor.x - attractor.x) * followEase;
      attractor.y += (targetAttractor.y - attractor.y) * followEase;

      ctx.clearRect(0, 0, width, height);
      ctx.globalCompositeOperation = "lighter";

      let closeCount = 0;
      const maxPullRadius = pointerActive ? 460 : 520;
      const pullStrength = pointerActive ? 0.042 : 0.014;
      const friction = Math.pow(0.976, step);

      for (const f of fireflies) {
        const dx = attractor.x - f.x;
        const dy = attractor.y - f.y;
        const distSq = dx * dx + dy * dy;
        const dist = Math.sqrt(distSq) || 1;
        const nx = dx / dist;
        const ny = dy / dist;

        // 1. Slow, organic nocturnal wandering drift
        const wanderAngle =
          Math.sin(tSec * f.wanderSpeed + f.wanderPhase) * Math.PI * 1.4 +
          Math.cos(tSec * f.wanderSpeed * 0.63 + f.pulsePhase) * 1.1;
        const wanderMag = 0.022 * f.depth;
        f.vx += Math.cos(wanderAngle) * wanderMag * step;
        f.vy += Math.sin(wanderAngle) * wanderMag * step;

        // 2. Collective gentle gravity + tangential orbit + inner comfort cushion
        if (dist < maxPullRadius) {
          const proximity = 1 - dist / maxPullRadius;
          const innerComfort = f.comfortRadius * (pointerActive ? 0.68 : 1.15);

          if (dist > innerComfort) {
            // Soft pull inward, strongest in the mid-ring so distant fireflies drift calmly
            const pull =
              pullStrength * (0.35 + proximity * 0.85) * (0.55 + f.depth * 0.55);
            f.vx += nx * pull * step;
            f.vy += ny * pull * step;
          } else {
            // Gentle personal-space cushion so fireflies spread around the cursor
            const push = (1 - dist / innerComfort) * 0.055 * (0.6 + f.depth * 0.4);
            f.vx -= nx * push * step;
            f.vy -= ny * push * step;
            closeCount++;
          }

          // Subtle tangential swirl so the swarm weaves gracefully around the focus
          const swirl =
            (pointerActive ? 0.026 : 0.012) *
            proximity *
            f.swirlDir *
            (0.5 + f.depth * 0.5);
          f.vx += -ny * swirl * step;
          f.vy += nx * swirl * step;
        } else {
          // Very light ambient pull so stragglers stay loosely part of the scene
          const ambientPull = 0.0045 * f.depth;
          f.vx += nx * ambientPull * step;
          f.vy += ny * ambientPull * step;
        }

        // Smooth air damping + soft speed ceiling so motion stays serene
        f.vx *= friction;
        f.vy *= friction;
        const speed = Math.hypot(f.vx, f.vy);
        const maxSpeed = 2.8 * (0.65 + f.depth * 0.55);
        if (speed > maxSpeed) {
          const clamp = maxSpeed / speed;
          f.vx *= clamp;
          f.vy *= clamp;
        }

        f.x += f.vx * step;
        f.y += f.vy * step;

        // Soft wrap around generous screen margins so fireflies drift in and out naturally
        const margin = 44;
        if (f.x < -margin) f.x = width + margin;
        else if (f.x > width + margin) f.x = -margin;
        if (f.y < -margin) f.y = height + margin;
        else if (f.y > height + margin) f.y = -margin;

        // 3. Bioluminescent breathing pulse (real fireflies brighten & dim slowly)
        const pulseWave = 0.5 + 0.5 * Math.sin(tSec * f.pulseSpeed + f.pulsePhase);
        // Curve the pulse so fireflies spend time dimly glowing and softly flare bright
        const glowIntensity = 0.24 + Math.pow(pulseWave, 1.8) * 0.76;
        const alpha = glowIntensity * (0.28 + f.depth * 0.58);
        const drawRadius = f.baseRadius * (0.86 + glowIntensity * 0.34);
        const drawSize = drawRadius * 7.2;

        const sprite = sprites[f.spriteIndex] ?? sprites[0];
        if (!sprite) continue;

        ctx.globalAlpha = alpha;
        ctx.drawImage(
          sprite,
          f.x - drawSize * 0.5,
          f.y - drawSize * 0.5,
          drawSize,
          drawSize,
        );

        // Subtle luminous tail when a firefly glides quickly (e.g., on cursor sweep/ripple)
        if (speed > 1.15) {
          ctx.globalAlpha = alpha * Math.min(0.45, (speed - 1.15) * 0.22);
          ctx.drawImage(
            sprite,
            f.x - f.vx * 2.2 - drawSize * 0.38,
            f.y - f.vy * 2.2 - drawSize * 0.38,
            drawSize * 0.76,
            drawSize * 0.76,
          );
        }
      }

      // If the swarm clusters tightly around the cursor for a while, send a gentle breath outward
      if (
        pointerActive &&
        crowdCooldown <= 0 &&
        closeCount > fireflies.length * 0.36
      ) {
        triggerGentleRipple(attractor.x, attractor.y, 0.72);
        crowdCooldown = 3.2;
      }

      ctx.globalAlpha = 1;
      ctx.globalCompositeOperation = "source-over";
    };

    rafId = requestAnimationFrame(frame);

    return () => {
      cancelAnimationFrame(rafId);
      window.removeEventListener("pointermove", onPointerMove);
      window.removeEventListener("pointerdown", onPointerDown);
      document.removeEventListener("mouseleave", onPointerLeave);
      window.removeEventListener("resize", onResize);
    };
  }, [active, allowsMotion]);

  if (!active || !allowsMotion) return null;

  return <canvas ref={canvasRef} className={className} aria-hidden="true" />;
}
