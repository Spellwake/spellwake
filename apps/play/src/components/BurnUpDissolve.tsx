import {
  useEffect,
  useRef,
  type CSSProperties,
  type ReactElement,
  type ReactNode,
} from "react";
import { useAllowsControlMotion } from "@spellwake/ui";

type BurnParticle = {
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

function burnWaveOffset(nx: number, timeSec: number): number {
  return (
    Math.sin(nx * 14.0 + timeSec * 7.2) * 6.5 +
    Math.sin(nx * 29.0 - timeSec * 10.5) * 3.2 +
    Math.cos(nx * 7.5 + timeSec * 4.4) * 4.0
  );
}

export interface BurnUpDissolveProps {
  /** When true, plays the bottom-to-top fiery burn-up dissolve and calls `onComplete`. */
  burning: boolean;
  /** Fires once the burn front has consumed the element and embers fade. */
  onComplete: () => void;
  /** Border radius matching the wrapped card (default `"18px"`). */
  borderRadius?: string | undefined;
  children: ReactNode;
}

/**
 * Reusable HTML5 2D Canvas + CSS mask burn-up dissolve wrapper. Works in all
 * modern browsers with zero WebGL contexts, sharing Spellwake's phoenix ember
 * palette with `PhoenixSwapCanvas`.
 */
export function BurnUpDissolve({
  burning,
  onComplete,
  borderRadius = "18px",
  children,
}: BurnUpDissolveProps): ReactElement {
  const animate = useAllowsControlMotion();
  const contentRef = useRef<HTMLDivElement | null>(null);
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const onCompleteRef = useRef(onComplete);
  onCompleteRef.current = onComplete;

  useEffect(() => {
    if (!burning) return;

    const contentEl = contentRef.current;
    const canvas = canvasRef.current;

    if (!animate || !contentEl || !canvas) {
      const timer = window.setTimeout(() => onCompleteRef.current(), 180);
      return () => window.clearTimeout(timer);
    }

    const ctx = canvas.getContext("2d");
    if (!ctx) {
      const timer = window.setTimeout(() => onCompleteRef.current(), 180);
      return () => window.clearTimeout(timer);
    }

    const rect = canvas.getBoundingClientRect();
    const width = Math.max(1, rect.width);
    const height = Math.max(1, rect.height);
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    canvas.width = Math.round(width * dpr);
    canvas.height = Math.round(height * dpr);
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);

    const particles: BurnParticle[] = [];
    const BURN_DURATION = 0.68; // seconds for flame front to sweep bottom -> top
    const TAIL_DURATION = 0.22; // seconds for trailing embers to dissipate
    const startNow = performance.now();
    let lastNow = startNow;
    let rafId = 0;
    let finished = false;

    const spawnAlongFront = (frontY: number, timeSec: number) => {
      const count = Math.min(18, Math.max(6, Math.round(width / 75)));
      for (let i = 0; i < count; i++) {
        const x = Math.random() * width;
        const y = frontY + burnWaveOffset(x / width, timeSec) + (Math.random() - 0.5) * 6;
        const roll = Math.random();
        const kind: BurnParticle["kind"] =
          roll < 0.28 ? "spark" : roll < 0.72 ? "ember" : "ash";
        particles.push({
          x,
          y,
          vx: (Math.random() - 0.5) * (kind === "spark" ? 58 : 26),
          vy: -(kind === "spark" ? 68 + Math.random() * 64 : 28 + Math.random() * 44),
          size:
            kind === "spark"
              ? 1.0 + Math.random() * 1.4
              : kind === "ember"
                ? 1.8 + Math.random() * 2.4
                : 2.0 + Math.random() * 2.6,
          life: 0,
          maxLife: kind === "spark" ? 0.34 + Math.random() * 0.28 : 0.48 + Math.random() * 0.38,
          kind,
          wobblePhase: Math.random() * Math.PI * 2,
          wobbleSpeed: 4 + Math.random() * 5,
          hue: 22 + Math.random() * 26,
        });
      }
    };

    const tick = (now: number) => {
      const dt = Math.min(0.05, (now - lastNow) / 1000);
      lastNow = now;
      const elapsed = (now - startNow) / 1000;
      const rawProgress = Math.min(1, elapsed / BURN_DURATION);
      // Smooth ease-in-out sweep
      const progress =
        rawProgress < 0.5
          ? 2 * rawProgress * rawProgress
          : 1 - Math.pow(-2 * rawProgress + 2, 2) / 2;

      // Advance the CSS mask upward in lockstep with the burn front
      const consumedPct = Math.min(108, progress * 108);
      const fadeStart = Math.max(0, consumedPct - 6);
      const mask = `linear-gradient(to top, transparent ${fadeStart.toFixed(1)}%, #000 ${(consumedPct + 6).toFixed(1)}%)`;
      contentEl.style.maskImage = mask;
      contentEl.style.webkitMaskImage = mask;

      ctx.clearRect(0, 0, width, height);

      const frontY = height + 10 - progress * (height + 24);
      if (rawProgress < 1) {
        spawnAlongFront(frontY, elapsed);

        // Draw organic molten burn front across the full card width
        const steps = Math.max(32, Math.round(width / 16));
        const traceWave = () => {
          ctx.beginPath();
          for (let i = 0; i <= steps; i++) {
            const nx = i / steps;
            const x = nx * width;
            const y = frontY + burnWaveOffset(nx, elapsed);
            if (i === 0) ctx.moveTo(x, y);
            else ctx.lineTo(x, y);
          }
        };

        const edgeAlpha =
          rawProgress < 0.1
            ? rawProgress / 0.1
            : rawProgress > 0.88
              ? Math.max(0, (1 - rawProgress) / 0.12)
              : 1;

        ctx.save();
        ctx.lineCap = "round";
        ctx.lineJoin = "round";

        // Outer crimson-orange heat aura
        traceWave();
        ctx.strokeStyle = `rgba(224, 68, 18, ${(0.55 * edgeAlpha).toFixed(3)})`;
        ctx.lineWidth = 18;
        ctx.shadowColor = "rgba(255, 110, 28, 0.85)";
        ctx.shadowBlur = 18;
        ctx.stroke();

        // Mid molten amber glow
        traceWave();
        ctx.strokeStyle = `rgba(255, 166, 52, ${(0.88 * edgeAlpha).toFixed(3)})`;
        ctx.lineWidth = 6.5;
        ctx.shadowBlur = 10;
        ctx.stroke();

        // Incandescent white-gold core
        traceWave();
        ctx.strokeStyle = `rgba(255, 245, 206, ${(0.95 * edgeAlpha).toFixed(3)})`;
        ctx.lineWidth = 2.2;
        ctx.shadowBlur = 4;
        ctx.stroke();
        ctx.restore();
      }

      // Update & render embers, sparks, and rising ash
      for (let i = particles.length - 1; i >= 0; i--) {
        const p = particles[i]!;
        p.life += dt;
        if (p.life >= p.maxLife) {
          particles.splice(i, 1);
          continue;
        }
        const tLife = p.life / p.maxLife;
        const alpha = (1 - tLife) * (tLife < 0.15 ? tLife / 0.15 : 1);
        p.x += (p.vx + Math.sin(elapsed * p.wobbleSpeed + p.wobblePhase) * 18) * dt;
        p.y += p.vy * dt;
        p.vy *= 0.985;

        if (p.kind === "ash") {
          ctx.fillStyle = `rgba(62, 54, 48, ${(alpha * 0.65).toFixed(3)})`;
          ctx.beginPath();
          ctx.arc(p.x, p.y, p.size * (1 - tLife * 0.35), 0, Math.PI * 2);
          ctx.fill();
        } else {
          const light = p.kind === "spark" ? 84 : 62;
          ctx.fillStyle = `hsla(${p.hue}, 100%, ${light}%, ${alpha.toFixed(3)})`;
          ctx.beginPath();
          ctx.arc(p.x, p.y, p.size * (1 - tLife * 0.4), 0, Math.PI * 2);
          ctx.fill();
        }
      }

      if (elapsed >= BURN_DURATION + TAIL_DURATION && !finished) {
        finished = true;
        onCompleteRef.current();
        return;
      }

      rafId = window.requestAnimationFrame(tick);
    };

    rafId = window.requestAnimationFrame(tick);
    return () => {
      if (rafId) window.cancelAnimationFrame(rafId);
      contentEl.style.maskImage = "";
      contentEl.style.webkitMaskImage = "";
    };
  }, [burning, animate]);

  const wrapperStyle: CSSProperties = {
    position: "relative",
    width: "100%",
    borderRadius,
    pointerEvents: burning ? "none" : undefined,
  };

  return (
    <div style={wrapperStyle}>
      <div
        ref={contentRef}
        style={{
          width: "100%",
          opacity: burning && !animate ? 0 : 1,
          transition: !animate ? "opacity 180ms ease" : undefined,
        }}
      >
        {children}
      </div>
      {burning && animate ? (
        <canvas
          ref={canvasRef}
          aria-hidden="true"
          style={{
            position: "absolute",
            inset: 0,
            width: "100%",
            height: "100%",
            pointerEvents: "none",
            zIndex: 10,
            borderRadius,
          }}
        />
      ) : null}
    </div>
  );
}
