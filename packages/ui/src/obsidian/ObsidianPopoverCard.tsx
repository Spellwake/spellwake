import type { ReactElement, ReactNode } from "react";
import * as s from "./obsidian.css";

export interface ObsidianPopoverCardProps {
  title: string;
  body?: string;
  actions: ReactNode;
  className?: string;
}

/**
 * Floating frosted obsidian confirmation or quick-action surface.
 * Intentionally omits web-modal header bars and [X] close chrome.
 */
export function ObsidianPopoverCard({
  title,
  body,
  actions,
  className,
}: ObsidianPopoverCardProps): ReactElement {
  return (
    <div
      className={[s.popoverCard, className].filter(Boolean).join(" ")}
      role="group"
      aria-label={title}
    >
      <h3 className={s.popoverTitle}>{title}</h3>
      {body && <p className={s.popoverBody}>{body}</p>}
      <div className={s.popoverActions}>{actions}</div>
    </div>
  );
}
