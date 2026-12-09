import { useEffect, useRef, type ReactElement } from "react";

export type PhoenixPhase = "burning" | "rebirth";

type EmberParticle = {
  x: number;
  y: number;
  vx: number;
  vy: number;
  size: number;
  life: number;
  maxLife: number;
  kind: "ember" | "ash" | "spark";
  wobblePhase: number;
  wobbleSpeed: number;
  hue: number;
};

/** Exact inner diameter of the 156px circular Daily Quest medallion. */
const CANVAS_SIZE = 156;
const MEDALLION_RADIUS = 76;
const CENTER = CANVAS_SIZE / 2;

/** Organic jagged burn-front Y coordinate for a given horizontal X and burn progress (0..1). */
function burnEdgeY(x: number, progress: number, timeSec: number): number {
  const base = CENTER + MEDALLION_RADIUS - progress * (MEDALLION_RADIUS * 2 + 10);
  const nx = (x - CENTER) / MEDALLION_RADIUS;
  const wave =
    Math.sin(nx * 5.2 + timeSec * 7.5) * 5.5 +
    Math.sin(nx * 11.4 - timeSec * 10.2) * 2.8 +
    Math.cos(nx * 2.8 + timeSec * 4.1) * 3.4;
  return base + wave;
}

/**
 * Pure HTML5 2D `<canvas>` Phoenix Burn-Out & Rebirth VFX overlay strictly
 * clipped inside the 156px circular Daily Quest medallion. Works across all
 * browsers with zero WebGL contexts and cleanly stops its rAF loop when idle.
 */
export function PhoenixSwapCanvas({
  phase,
  onBurnPeak,
  onComplete,
}: {
  phase: PhoenixPhase;
  /** Fires once the burn front finishes consuming the old medallion. */
  onBurnPeak?: (() => void) | undefined;
  /** Fires once the rebirth particles have fully dissipated. */
  onComplete?: (() => void) | undefined;
}): ReactElement {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const phaseRef = useRef<PhoenixPhase>(phase);
  const onBurnPeakRef = useRef(onBurnPeak);
  const onCompleteRef = useRef(onComplete);
  onBurnPeakRef.current = onBurnPeak;
  onCompleteRef.current = onComplete;

  useEffect(() => {
    phaseRef.current = phase;
  }, [phase]);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    canvas.width = Math.round(CANVAS_SIZE * dpr);
    canvas.height = Math.round(CANVAS_SIZE * dpr);
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);

    const particles: EmberParticle[] = [];
    let burnProgress = 0;
    let rebirthTime = 0;
    let peakNotified = false;
    let rebirthBurstSpawned = false;
    let completed = false;
    let rafId = 0;
    let lastNow = performance.now();
    const startNow = lastNow;

    const spawnEmberAt = (x: number, y: number, kind: EmberParticle["kind"]) => {
      if (kind === "spark") {
        const angle = Math.atan2(y - CENTER, x - CENTER) + (Math.random() - 0.5) * 0.65;
        const speed = 26 + Math.random() * 52;
        particles.push({
          x,
          y,
          vx: Math.cos(angle) * speed,
          vy: Math.sin(angle) * speed - 18,
          size: 0.9 + Math.random() * 1.3,
          life: 0,
          maxLife: 0.36 + Math.random() * 0.34,
          kind,
          wobblePhase: Math.random() * Math.PI * 2,
          wobbleSpeed: 5 + Math.random() * 5,
          hue: 38 + Math.random() * 14,
        });
        return;
      }
      if (kind === "ash") {
        particles.push({
          x,
          y,
          vx: (Math.random() - 0.5) * 22,
          vy: -(22 + Math.random() * 34),
          size: 1.4 + Math.random() * 2.0,
          life: 0,
          maxLife: 0.45 + Math.random() * 0.36,
          kind,
          wobblePhase: Math.random() * Math.PI * 2,
          wobbleSpeed: 3 + Math.random() * 4,
          hue: 24,
        });
        return;
      }
      particles.push({
        x,
        y,
        vx: (Math.random() - 0.5) * 24,
        vy: -(40 + Math.random() * 64),
        size: 0.9 + Math.random() * 1.4,
        life: 0,
        maxLife: 0.34 + Math.random() * 0.36,
        kind: "ember",
        wobblePhase: Math.random() * Math.PI * 2,
        wobbleSpeed: 6 + Math.random() * 6,
        hue: 22 + Math.random() * 28,
      });
    };

    const spawnRebirthBurst = () => {
      // Phoenix ring of golden sparks & ascending flame motes expanding inside the medallion.
      for (let i = 0; i < 32; i++) {
        const theta = (i / 32) * Math.PI * 2 + (Math.random() - 0.5) * 0.16;
        const r = MEDALLION_RADIUS * (0.28 + Math.random() * 0.32);
        spawnEmberAt(
          CENTER + Math.cos(theta) * r,
          CENTER + Math.sin(theta) * r,
          i % 3 === 0 ? "ember" : "spark",
        );
      }
    };

    const tick = (now: number) => {
      const dt = Math.min((now - lastNow) / 1000, 0.05);
      lastNow = now;
      const elapsedSec = (now - startNow) / 1000;
      const currentPhase = phaseRef.current;

      ctx.clearRect(0, 0, CANVAS_SIZE, CANVAS_SIZE);

      // Clip ALL burn, rebirth, glow, and particle rendering strictly inside the circular medallion.
      ctx.save();
      ctx.beginPath();
      ctx.arc(CENTER, CENTER, MEDALLION_RADIUS, 0, Math.PI * 2);
      ctx.clip();

      if (currentPhase === "burning") {
        // Sweep burn front from bottom to top over ~0.48s, holding a subtle simmer if API is still in flight.
        burnProgress = Math.min(1, burnProgress + dt / 0.48);

        if (burnProgress >= 0.96 && !peakNotified) {
          peakNotified = true;
          onBurnPeakRef.current?.();
        }

        // Dark charred veil over the already-consumed lower region.
        ctx.beginPath();
        ctx.moveTo(CENTER - MEDALLION_RADIUS - 4, CENTER + MEDALLION_RADIUS + 6);
        for (let x = CENTER - MEDALLION_RADIUS - 4; x <= CENTER + MEDALLION_RADIUS + 4; x += 4) {
          ctx.lineTo(x, burnEdgeY(x, burnProgress, elapsedSec));
        }
        ctx.lineTo(CENTER + MEDALLION_RADIUS + 4, CENTER + MEDALLION_RADIUS + 6);
        ctx.closePath();

        const charGrad = ctx.createLinearGradient(
          CENTER,
          CENTER + MEDALLION_RADIUS - burnProgress * MEDALLION_RADIUS * 2 - 20,
          CENTER,
          CENTER + MEDALLION_RADIUS + 8,
        );
        charGrad.addColorStop(0, "rgba(26, 12, 6, 0.68)");
        charGrad.addColorStop(0.28, "rgba(10, 8, 12, 0.9)");
        charGrad.addColorStop(1, "rgba(8, 10, 16, 0.97)");
        ctx.fillStyle = charGrad;
        ctx.fill();

        // Glowing molten phoenix burn front: flickering flame tongues + crisp incandescent ember line.
        if (burnProgress < 0.99) {
          ctx.save();
          ctx.globalCompositeOperation = "lighter";

          for (let x = CENTER - MEDALLION_RADIUS + 4; x <= CENTER + MEDALLION_RADIUS - 4; x += 9) {
            const y = burnEdgeY(x, burnProgress, elapsedSec);
            const flicker =
              0.55 + 0.45 * Math.sin(x * 0.23 + elapsedSec * 19.0) * Math.cos(x * 0.11 - elapsedSec * 13.0);
            const flameH = 12 + flicker * 22;
            const fg = ctx.createLinearGradient(x, y + 4, x, y - flameH);
            fg.addColorStop(0, "rgba(255, 224, 132, 0.6)");
            fg.addColorStop(0.35, "rgba(246, 118, 28, 0.38)");
            fg.addColorStop(1, "rgba(180, 38, 12, 0)");
            ctx.fillStyle = fg;
            ctx.beginPath();
            ctx.ellipse(x, y - flameH * 0.35, 6 + flicker * 3.5, flameH * 0.58, 0, 0, Math.PI * 2);
            ctx.fill();
          }

          ctx.shadowColor = "rgba(255, 124, 28, 0.9)";
          ctx.shadowBlur = 10;
          ctx.beginPath();
          for (let x = CENTER - MEDALLION_RADIUS - 2; x <= CENTER + MEDALLION_RADIUS + 2; x += 3) {
            const y = burnEdgeY(x, burnProgress, elapsedSec);
            if (x === CENTER - MEDALLION_RADIUS - 2) ctx.moveTo(x, y);
            else ctx.lineTo(x, y);
          }
          ctx.lineWidth = 2.4;
          ctx.lineCap = "round";
          ctx.strokeStyle = "rgba(255, 246, 206, 0.96)";
          ctx.stroke();
          ctx.shadowBlur = 0;
          ctx.restore();
        }

        // Inner rim heat glow along the brass astrolabe bezel.
        ctx.save();
        ctx.globalCompositeOperation = "lighter";
        ctx.beginPath();
        ctx.arc(CENTER, CENTER, MEDALLION_RADIUS - 2, 0, Math.PI * 2);
        ctx.lineWidth = 3.5;
        ctx.strokeStyle = `rgba(255, 184, 76, ${0.34 + Math.sin(elapsedSec * 16) * 0.14})`;
        ctx.stroke();
        ctx.restore();

        // Spawn rising embers and ash curls along the active burn edge.
        if (burnProgress < 0.98) {
          for (let i = 0; i < 3; i++) {
            const rx = (Math.random() * 2 - 1) * (MEDALLION_RADIUS * 0.85);
            const px = CENTER + rx;
            const py = burnEdgeY(px, burnProgress, elapsedSec);
            const distSq = (px - CENTER) ** 2 + (py - CENTER) ** 2;
            if (distSq <= (MEDALLION_RADIUS - 2) ** 2) {
              spawnEmberAt(px, py, Math.random() < 0.25 ? "ash" : "ember");
            }
          }
        } else if (Math.random() < 0.35) {
          const theta = Math.random() * Math.PI * 2;
          spawnEmberAt(
            CENTER + Math.cos(theta) * MEDALLION_RADIUS * 0.62,
            CENTER + Math.sin(theta) * MEDALLION_RADIUS * 0.62,
            "ember",
          );
        }
      } else {
        // --- REBIRTH PHASE ---
        if (!rebirthBurstSpawned) {
          rebirthBurstSpawned = true;
          spawnRebirthBurst();
        }
        rebirthTime += dt;

        // 1. Warm golden phoenix core flash inside the medallion (0 -> 0.42s).
        if (rebirthTime < 0.42) {
          const t = rebirthTime / 0.42;
          const alpha = Math.pow(1 - t, 1.8) * 0.72;
          ctx.save();
          ctx.globalCompositeOperation = "lighter";
          const flash = ctx.createRadialGradient(
            CENTER,
            CENTER,
            2,
            CENTER,
            CENTER,
            MEDALLION_RADIUS * (0.45 + t * 0.55),
          );
          flash.addColorStop(0, `rgba(255, 250, 226, ${alpha})`);
          flash.addColorStop(0.45, `rgba(248, 198, 96, ${alpha * 0.72})`);
          flash.addColorStop(0.82, `rgba(218, 94, 34, ${alpha * 0.25})`);
          flash.addColorStop(1, "rgba(0, 0, 0, 0)");
          ctx.fillStyle = flash;
          ctx.beginPath();
          ctx.arc(CENTER, CENTER, MEDALLION_RADIUS, 0, Math.PI * 2);
          ctx.fill();
          ctx.restore();
        }

        // 2. Crisp expanding golden shockwave ring from center to inner bezel (0 -> 0.48s).
        if (rebirthTime < 0.48) {
          const t = rebirthTime / 0.48;
          const ease = 1 - Math.pow(1 - t, 3);
          const ringR = MEDALLION_RADIUS * (0.18 + ease * 0.79);
          const ringAlpha = (1 - t) * 0.88;
          ctx.save();
          ctx.globalCompositeOperation = "lighter";
          ctx.beginPath();
          ctx.arc(CENTER, CENTER, ringR, 0, Math.PI * 2);
          ctx.lineWidth = Math.max(1.2, (1 - t) * 4.2);
          ctx.strokeStyle = `rgba(255, 226, 152, ${ringAlpha})`;
          ctx.stroke();
          ctx.restore();
        }
      }

      // Update & draw all active embers, ash flakes, and golden rebirth sparks inside the clip.
      for (let i = particles.length - 1; i >= 0; i--) {
        const p = particles[i]!;
        p.life += dt;
        if (p.life >= p.maxLife) {
          particles.splice(i, 1);
          continue;
        }
        const t = p.life / p.maxLife;
        const fade = t < 0.15 ? t / 0.15 : 1 - (t - 0.15) / 0.85;
        p.wobblePhase += p.wobbleSpeed * dt;
        p.x += (p.vx + Math.sin(p.wobblePhase) * 14) * dt;
        p.y += p.vy * dt;
        p.vx *= 1 - dt * 1.6;
        if (p.kind === "spark") {
          p.vy -= 14 * dt;
        }

        ctx.save();
        if (p.kind === "ash") {
          ctx.fillStyle = `rgba(74, 62, 56, ${fade * 0.72})`;
          ctx.translate(p.x, p.y);
          ctx.rotate(p.wobblePhase);
          ctx.fillRect(-p.size * 0.7, -p.size * 0.4, p.size * 1.4, p.size * 0.8);
        } else {
          ctx.globalCompositeOperation = "lighter";
          const radius = Math.max(0.55, p.size * (1 - t * 0.45));
          ctx.beginPath();
          ctx.moveTo(p.x, p.y);
          ctx.lineTo(p.x - p.vx * 0.032, p.y - p.vy * 0.032);
          ctx.lineWidth = radius * 1.3;
          ctx.lineCap = "round";
          ctx.strokeStyle = `hsla(${p.hue}, 98%, 62%, ${fade * 0.65})`;
          ctx.stroke();

          ctx.fillStyle = `hsla(${p.hue + 14}, 100%, 92%, ${fade})`;
          ctx.beginPath();
          ctx.arc(p.x, p.y, radius * 0.95, 0, Math.PI * 2);
          ctx.fill();
        }
        ctx.restore();
      }

      ctx.restore();

      if (currentPhase === "rebirth" && rebirthTime >= 0.68 && particles.length === 0) {
        if (!completed) {
          completed = true;
          onCompleteRef.current?.();
        }
        return;
      }

      rafId = requestAnimationFrame(tick);
    };

    rafId = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(rafId);
  }, []);

  return (
    <canvas
      ref={canvasRef}
      aria-hidden="true"
      style={{
        position: "absolute",
        inset: 0,
        width: "100%",
        height: "100%",
        borderRadius: "50%",
        pointerEvents: "none",
        zIndex: 2,
      }}
    />
  );
}
