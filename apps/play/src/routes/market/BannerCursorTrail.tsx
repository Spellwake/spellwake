import { useEffect, useRef, type ReactElement, type RefObject } from "react";

type TrailPoint = {
  x: number;
  y: number;
  born: number;
};

type Spark = {
  x: number;
  y: number;
  vx: number;
  vy: number;
  size: number;
  born: number;
  life: number;
};

const TRAIL_LIFETIME_MS = 280;
const MAX_SPARKS = 26;
const SPARK_SPRITE_PX = 32;

let cachedSparkSprite: HTMLCanvasElement | null = null;
function getSparkSprite(): HTMLCanvasElement | null {
  if (cachedSparkSprite) return cachedSparkSprite;
  if (typeof document === "undefined") return null;
  const sprite = document.createElement("canvas");
  sprite.width = SPARK_SPRITE_PX;
  sprite.height = SPARK_SPRITE_PX;
  const sctx = sprite.getContext("2d");
  if (!sctx) return null;
  const half = SPARK_SPRITE_PX / 2;
  const grad = sctx.createRadialGradient(half, half, 0, half, half, half);
  grad.addColorStop(0, "rgba(255, 244, 212, 1)");
  grad.addColorStop(0.45, "rgba(232, 192, 114, 0.55)");
  grad.addColorStop(1, "rgba(232, 192, 114, 0)");
  sctx.fillStyle = grad;
  sctx.fillRect(0, 0, SPARK_SPRITE_PX, SPARK_SPRITE_PX);
  cachedSparkSprite = sprite;
  return sprite;
}

/**
 * Restrained golden trailing light and drifting motes scoped strictly to the
 * host banner element. Idles with zero animation frames when the pointer is away.
 */
export function BannerCursorTrail({
  hostRef,
  className,
}: {
  hostRef: RefObject<HTMLElement | null>;
  className: string;
}): ReactElement {
  const canvasRef = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    const host = hostRef.current;
    const canvas = canvasRef.current;
    if (!host || !canvas) return;
    if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;

    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    let width = 0;
    let height = 0;
    let dpr = 1;
    let rafId: number | null = null;
    let hovering = false;
    let auraAlpha = 0;
    let targetX = 0;
    let targetY = 0;
    let auraX = 0;
    let auraY = 0;
    let lastSparkX = 0;
    let lastSparkY = 0;
    let hasPointer = false;

    const trail: TrailPoint[] = [];
    const sparks: Spark[] = [];

    const resize = () => {
      const rect = host.getBoundingClientRect();
      dpr = Math.min(window.devicePixelRatio || 1, 2);
      width = Math.max(1, rect.width);
      height = Math.max(1, rect.height);
      canvas.width = Math.round(width * dpr);
      canvas.height = Math.round(height * dpr);
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    };

    resize();
    const ro = new ResizeObserver(resize);
    ro.observe(host);

    const spawnSpark = (x: number, y: number, now: number) => {
      if (sparks.length >= MAX_SPARKS) sparks.shift();
      const angle = Math.random() * Math.PI * 2;
      const speed = 6 + Math.random() * 14;
      sparks.push({
        x: x + (Math.random() - 0.5) * 8,
        y: y + (Math.random() - 0.5) * 8,
        vx: Math.cos(angle) * speed * 0.45,
        vy: -8 - Math.random() * 14,
        size: 1.2 + Math.random() * 1.5,
        born: now,
        life: 420 + Math.random() * 260,
      });
    };

    const draw = (now: number) => {
      rafId = null;
      ctx.clearRect(0, 0, width, height);

      // Smoothly ease ambient aura alpha & position.
      const goalAlpha = hovering ? 1 : 0;
      auraAlpha += (goalAlpha - auraAlpha) * (hovering ? 0.16 : 0.1);
      if (auraAlpha < 0.004) auraAlpha = 0;

      if (hasPointer) {
        auraX += (targetX - auraX) * 0.18;
        auraY += (targetY - auraY) * 0.18;
      }

      if (auraAlpha > 0 && hasPointer) {
        const radius = 128;
        const grad = ctx.createRadialGradient(
          auraX,
          auraY,
          0,
          auraX,
          auraY,
          radius,
        );
        grad.addColorStop(0, `rgba(248, 226, 170, ${(0.22 * auraAlpha).toFixed(3)})`);
        grad.addColorStop(0.42, `rgba(232, 192, 114, ${(0.1 * auraAlpha).toFixed(3)})`);
        grad.addColorStop(1, "rgba(232, 192, 114, 0)");
        ctx.fillStyle = grad;
        ctx.beginPath();
        ctx.arc(auraX, auraY, radius, 0, Math.PI * 2);
        ctx.fill();
      }

      // Prune expired trail points.
      while (trail.length > 0 && now - trail[0]!.born > TRAIL_LIFETIME_MS) {
        trail.shift();
      }

      // Draw tapered golden light ribbon with a wide low-alpha halo pass instead of shadowBlur.
      if (trail.length >= 2) {
        ctx.save();
        ctx.lineCap = "round";
        ctx.lineJoin = "round";
        for (let i = 1; i < trail.length; i += 1) {
          const prev = trail[i - 1]!;
          const curr = trail[i]!;
          const age = (now - curr.born) / TRAIL_LIFETIME_MS;
          const t = Math.max(0, 1 - age);
          const alpha = t * t * 0.55;
          if (alpha <= 0.01) continue;
          const coreWidth = Math.max(0.6, t * 3.2);
          ctx.beginPath();
          ctx.moveTo(prev.x, prev.y);
          ctx.lineTo(curr.x, curr.y);
          ctx.strokeStyle = `rgba(232, 192, 114, ${(alpha * 0.28).toFixed(3)})`;
          ctx.lineWidth = coreWidth * 3.4;
          ctx.stroke();
          ctx.strokeStyle = `rgba(246, 222, 164, ${alpha.toFixed(3)})`;
          ctx.lineWidth = coreWidth;
          ctx.stroke();
        }
        ctx.restore();
      }

      // Draw & update drifting golden motes using one pre-baked radial sprite.
      const sparkSprite = getSparkSprite();
      if (sparkSprite) {
        ctx.save();
        for (let i = sparks.length - 1; i >= 0; i -= 1) {
          const spark = sparks[i]!;
          const age = (now - spark.born) / spark.life;
          if (age >= 1) {
            sparks.splice(i, 1);
            continue;
          }
          const dt = 0.016;
          spark.x += spark.vx * dt;
          spark.y += spark.vy * dt;
          const fade = Math.sin(age * Math.PI);
          const alpha = fade * 0.78;
          const r = spark.size * (0.7 + 0.3 * (1 - age)) * 3.2;
          ctx.globalAlpha = alpha;
          ctx.drawImage(sparkSprite, spark.x - r, spark.y - r, r * 2, r * 2);
        }
        ctx.restore();
      } else {
        sparks.length = 0;
      }

      if (hovering || auraAlpha > 0 || trail.length > 0 || sparks.length > 0) {
        rafId = requestAnimationFrame(draw);
      }
    };

    const schedule = () => {
      if (rafId === null) {
        rafId = requestAnimationFrame(draw);
      }
    };

    const onEnter = (event: PointerEvent) => {
      if (event.pointerType === "touch") return;
      const rect = host.getBoundingClientRect();
      targetX = event.clientX - rect.left;
      targetY = event.clientY - rect.top;
      if (!hasPointer) {
        auraX = targetX;
        auraY = targetY;
        lastSparkX = targetX;
        lastSparkY = targetY;
        hasPointer = true;
      }
      hovering = true;
      schedule();
    };

    const onMove = (event: PointerEvent) => {
      if (event.pointerType === "touch") return;
      const rect = host.getBoundingClientRect();
      const x = event.clientX - rect.left;
      const y = event.clientY - rect.top;
      targetX = x;
      targetY = y;
      if (!hasPointer) {
        auraX = x;
        auraY = y;
        lastSparkX = x;
        lastSparkY = y;
        hasPointer = true;
      }
      hovering = true;
      const now = performance.now();
      trail.push({ x, y, born: now });
      if (trail.length > 24) trail.shift();

      const dx = x - lastSparkX;
      const dy = y - lastSparkY;
      if (dx * dx + dy * dy >= 18 * 18) {
        spawnSpark(x, y, now);
        lastSparkX = x;
        lastSparkY = y;
      }
      schedule();
    };

    const onLeave = () => {
      hovering = false;
      schedule();
    };

    host.addEventListener("pointerenter", onEnter, { passive: true });
    host.addEventListener("pointermove", onMove, { passive: true });
    host.addEventListener("pointerleave", onLeave, { passive: true });

    return () => {
      ro.disconnect();
      host.removeEventListener("pointerenter", onEnter);
      host.removeEventListener("pointermove", onMove);
      host.removeEventListener("pointerleave", onLeave);
      if (rafId !== null) cancelAnimationFrame(rafId);
    };
  }, [hostRef]);

  return <canvas ref={canvasRef} className={className} aria-hidden="true" />;
}
