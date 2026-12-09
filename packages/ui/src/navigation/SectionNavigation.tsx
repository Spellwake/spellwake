import { useState, type MouseEvent, type ReactNode } from "react";
import { NotificationDot } from "../feedback/NotificationDot";
import * as s from "./navigation.css";
export interface SectionLink {
  href: string;
  label: string;
  icon: ReactNode;
  placement?: "top" | "bottom";
  /** Renders a luminous gold notification dot at the top-right corner of the section icon. */
  hasNotification?: boolean;
}
export interface SectionNavigationProps {
  label: string;
  links: readonly SectionLink[];
  currentHref: string;
  /** "clear" removes the rail's own panel so the host's surface shows through. */
  surface?: "panel" | "clear";
  onNavigate?: (
    event: MouseEvent<HTMLAnchorElement>,
    link: SectionLink,
  ) => void;
}
/** Native links keep browser navigation, including modified clicks and opening a new tab. */
export function SectionNavigation({
  label,
  links,
  currentHref,
  surface = "panel",
  onNavigate,
}: SectionNavigationProps) {
  const [hoveredHref, setHoveredHref] = useState<string | null>(null);
  return (
    <nav
      aria-label={label}
      className={[s.theme, s.rail, surface === "clear" ? s.clearRail : ""].join(
        " ",
      )}
      onMouseLeave={() => setHoveredHref(null)}
    >
      {links.map((link, index) => {
        const isCurrent = link.href === currentHref;
        const isHovered = !isCurrent && hoveredHref === link.href;
        const isFirstBottom =
          link.placement === "bottom" &&
          links[index - 1]?.placement !== "bottom";
        return (
          <div
            key={link.href}
            className={isFirstBottom ? s.railBottom : undefined}
          >
            <a
              href={link.href}
              className={s.link}
              aria-current={isCurrent ? "page" : undefined}
              onMouseEnter={() => setHoveredHref(link.href)}
              onFocus={() => setHoveredHref(link.href)}
              onBlur={() =>
                setHoveredHref((prev) => (prev === link.href ? null : prev))
              }
              onClick={(event) => {
                if (
                  event.defaultPrevented ||
                  event.button !== 0 ||
                  event.metaKey ||
                  event.ctrlKey ||
                  event.altKey ||
                  event.shiftKey
                )
                  return;
                onNavigate?.(event, link);
              }}
            >
              <span
                aria-hidden
                className={s.railHover}
                data-visible={isHovered ? "true" : "false"}
              />
              <span
                aria-hidden
                className={s.railMark}
                data-visible={isCurrent ? "true" : "false"}
              />
              <span aria-hidden className={s.railIcon}>
                {link.icon}
                {link.hasNotification && (
                  <NotificationDot
                    size="sm"
                    placement="corner"
                    className={s.railDot}
                  />
                )}
              </span>
              <span className={s.railLabel}>{link.label}</span>
            </a>
          </div>
        );
      })}
    </nav>
  );
}
