import { useLayoutEffect, useRef, useState, type ComponentProps } from "react";
import { useAllowsControlMotion } from "@spellwake/ui";
import { CardFace } from "./CardFace";
import { turn } from "./card-interaction.css";

/** Key by printing. Both preview sizes swap the face at the same edge-on frame. */
export function CardPreviewFace({ flipped, url, name, ...props }:
  ComponentProps<typeof CardFace> & { flipped: boolean }) {
  const motion = useAllowsControlMotion();
  const [shown, setShown] = useState({ url, name });
  const [flipPhase, setFlipPhase] = useState<"idle" | "out" | "prep" | "in">("idle");
  const previous = useRef(flipped);

  useLayoutEffect(() => {
    if (previous.current === flipped || !motion) {
      previous.current = flipped;
      setShown(current => current.url === url && current.name === name ? current : { url, name });
      setFlipPhase("idle");
      return;
    }
    previous.current = flipped;
    setFlipPhase("out");
    let frame = 0;
    const mid = window.setTimeout(() => {
      setShown({ url, name });
      setFlipPhase("prep");
      frame = requestAnimationFrame(() => {
        frame = requestAnimationFrame(() => setFlipPhase("in"));
      });
    }, 155);
    const end = window.setTimeout(() => setFlipPhase("idle"), 390);
    return () => {
      clearTimeout(mid);
      clearTimeout(end);
      cancelAnimationFrame(frame);
    };
  }, [flipped, motion, url, name]);

  const flipStyle =
    flipPhase === "out"
      ? {
          transform: "perspective(1200px) rotateY(90deg) scale(1.03)",
          transition: "transform 150ms cubic-bezier(0.4, 0, 1, 1)",
        }
      : flipPhase === "prep"
        ? {
            transform: "perspective(1200px) rotateY(-90deg) scale(1.03)",
            transition: "none",
          }
        : flipPhase === "in"
          ? {
              transform: "perspective(1200px) rotateY(0deg) scale(1)",
              transition: "transform 190ms cubic-bezier(0, 0, 0.2, 1)",
            }
          : undefined;

  return (
    <div className={turn} style={flipStyle}>
      <CardFace {...props} {...shown} />
    </div>
  );
}
