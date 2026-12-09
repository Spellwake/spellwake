import type { ReactElement } from "react";
import * as s from "./notification-dot.css";

export type NotificationDotProps = {
  /** Dot diameter: "sm" (6.5px) for compact/sidebar/menu items, "md" (8px) for top nav/header triggers, "lg" (11px) luminous sparkle for card/pack grid tiles. */
  size?: "sm" | "md" | "lg" | undefined;
  /** "corner" positions the dot in the top-right corner of a relative host; "inline" keeps it in flow. */
  placement?: "inline" | "corner" | undefined;
  /** Optional class override for host-specific corner offsets. */
  className?: string | undefined;
};

/**
 * Decorative gold light indicator for unread or pending attention.
 * The containing interactive control carries the accessible status in its label.
 */
export function NotificationDot({
  size = "md",
  placement = "inline",
  className,
}: NotificationDotProps): ReactElement {
  const sizeClass = size === "sm" ? s.sm : size === "lg" ? s.lg : s.md;
  return (
    <span
      aria-hidden="true"
      data-notification-dot="true"
      className={[
        s.dot,
        sizeClass,
        placement === "corner" ? s.corner : "",
        className ?? "",
      ]
        .filter(Boolean)
        .join(" ")}
    />
  );
}
