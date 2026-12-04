import type { ButtonHTMLAttributes, ReactElement, ReactNode } from "react";
import { trackPointerLight } from "../pointer-light";
import * as s from "./obsidian.css";

export type ObsidianButtonVariant =
  | "primary"
  | "framedGold"
  | "secondary"
  | "ghost"
  | "danger"
  | "icon";

export type ObsidianButtonSize = "sm" | "md" | "lg" | "icon" | "iconSm";

export interface ObsidianButtonProps
  extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: ObsidianButtonVariant;
  size?: ObsidianButtonSize;
  /** Shows a subtle sculpted brass unread dot on icon buttons. */
  unread?: boolean;
  children: ReactNode;
}

/**
 * Obsidian Glass & Sculpted Gold action control.
 * - primary: solid sculpted champagne-gold CTA (high-priority confirm / pass turn)
 * - framedGold: smoked obsidian glass framed in glowing brushed gold (+ Create deck)
 * - secondary / icon: saturated frosted obsidian glass
 */
export function ObsidianButton({
  variant = "secondary",
  size,
  unread = false,
  type = "button",
  className,
  children,
  ...rest
}: ObsidianButtonProps): ReactElement {
  const resolvedSize: ObsidianButtonSize =
    size ?? (variant === "icon" ? "icon" : "md");
  const { onPointerMove, ...buttonRest } = rest;
  return (
    <button
      type={type}
      className={[
        s.buttonBase,
        s.buttonVariant[variant],
        s.buttonSize[resolvedSize],
        className,
      ]
        .filter(Boolean)
        .join(" ")}
      onPointerMove={(event) => {
        trackPointerLight(event);
        onPointerMove?.(event);
      }}
      {...buttonRest}
    >
      {children}
      {unread && <span className={s.unreadPip} aria-hidden="true" />}
    </button>
  );
}
