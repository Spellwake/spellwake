import { useRef, type ReactElement } from "react";
import { useHref, useLocation, useNavigate } from "react-router-dom";
import { SectionNavigation } from "@spellwake/ui";
import type { Destination } from "../../routes/navigation";
import { usePrefetchRoute } from "../../routes/route-preload";

/** Desktop side rail for the current destination's sections. */
export function SectionRail({
  destination,
  sectionNotifications,
}: {
  destination: Destination;
  /** Section paths that currently have pending attention. */
  sectionNotifications?: Partial<Record<string, boolean>>;
}): ReactElement {
  const navigate = useNavigate();
  const { pathname } = useLocation();
  const prefetchRoute = usePrefetchRoute();
  const lastWarmedHrefRef = useRef<string | null>(null);
  const base = useHref("/").replace(/\/$/, "");
  const links = destination.sections.map((section) => ({
    href: base + section.path,
    label: section.label,
    icon: section.icon,
    path: section.path,
    ...(section.placement ? { placement: section.placement } : {}),
    ...(sectionNotifications?.[section.path] ? { hasNotification: true } : {}),
  }));
  const warmHoveredAnchor = (target: EventTarget | null) => {
    if (!(target instanceof Element)) return;
    const href = target.closest("a")?.getAttribute("href");
    if (!href || href === lastWarmedHrefRef.current) return;
    lastWarmedHrefRef.current = href;
    const match = links.find((candidate) => candidate.href === href);
    if (match) prefetchRoute(match.path);
  };
  return (
    <div
      style={{ display: "contents" }}
      onPointerOver={(event) => warmHoveredAnchor(event.target)}
      onPointerLeave={() => {
        lastWarmedHrefRef.current = null;
      }}
      onFocus={(event) => warmHoveredAnchor(event.target)}
    >
      <SectionNavigation
        label={destination.label}
        links={links}
        currentHref={base + pathname}
        surface="clear"
        onNavigate={(event, link) => {
          const target = links.find(
            (candidate) => candidate.href === link.href,
          );
          if (!target) return;
          event.preventDefault();
          void navigate(target.path);
        }}
      />
    </div>
  );
}
