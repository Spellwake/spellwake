import {
  Fragment,
  useLayoutEffect,
  useRef,
  useState,
  type ReactElement,
  type ReactNode,
} from "react";
import * as Menu from "@radix-ui/react-dropdown-menu";
import { NotificationDot } from "../feedback/NotificationDot";
import { OverlayFrame, pointer } from "./OverlayFrame";
import * as s from "./overlays.css";
export interface MenuCommand {
  id: string;
  label: string;
  leading?: ReactNode;
  /** Optional trailing glyph (e.g. external-link arrow) aligned at the far right of the menu item. */
  trailing?: ReactNode;
  /** When set, renders the menu item as a new-tab anchor (`target="_blank" rel="noopener noreferrer"`). */
  href?: string;
  detail?: string;
  danger?: boolean;
  disabled?: boolean;
  current?: boolean;
  dividerBefore?: boolean;
  /** Renders a luminous gold notification dot on this menu item. */
  hasNotification?: boolean;
  /** Optional trailing pill badge (e.g. "×2") rendered at the far right of the menu item. */
  badge?: string;
}
export interface ActionMenuProps {
  label: string;
  trigger: ReactElement;
  commands: readonly MenuCommand[];
  onCommand: (id: string) => void;
  disabled?: boolean;
  defaultOpen?: boolean;
  heading?: string;
  onOpenChange?: (open: boolean) => void;
  className?: string;
  alignOffset?: number;
  /** Optional portal container (e.g. inside a native <dialog> top layer). */
  portalContainer?: HTMLElement | null;
}
/** The caller supplies commands for this context and owns their effects and confirmations. */
export function ActionMenu({
  label,
  trigger,
  commands,
  onCommand,
  disabled = false,
  defaultOpen = false,
  heading,
  onOpenChange,
  className = "",
  alignOffset = 0,
  portalContainer,
}: ActionMenuProps) {
  const marker = useRef<SVGSVGElement>(null);
  const probeRef = useRef<HTMLSpanElement>(null);
  const [autoDialog, setAutoDialog] = useState<HTMLElement | null>(null);
  useLayoutEffect(() => {
    if (portalContainer !== undefined) return;
    setAutoDialog(probeRef.current?.closest("dialog") ?? null);
  }, [portalContainer]);
  const resolvedContainer = portalContainer ?? autoDialog ?? undefined;
  return (
    <Menu.Root
      {...(onOpenChange ? { onOpenChange } : {})}
      defaultOpen={defaultOpen}
      modal={false}
    >
      <span ref={probeRef} style={{ display: "none" }} aria-hidden="true" />
      <Menu.Trigger asChild disabled={disabled}>
        {trigger}
      </Menu.Trigger>
      <Menu.Portal container={resolvedContainer}>
        <Menu.Content
          aria-label={label}
          align="end"
          sideOffset={pointer.gap}
          alignOffset={alignOffset}
          collisionPadding={8}
          loop
          onPointerMoveCapture={(event) => {
            event.currentTarget.dataset.input = "pointer";
          }}
          onKeyDownCapture={(event) => {
            event.currentTarget.dataset.input = "keyboard";
          }}
          arrowPadding={pointer.corner}
          className={[s.menu, className].join(" ")}
        >
          <div className={s.scrollArea}>
            {heading && (
              <>
                <Menu.Label className={s.menuHeading}>{heading}</Menu.Label>
                <Menu.Separator asChild>
                  <hr className={s.divider} />
                </Menu.Separator>
              </>
            )}
            {commands.map((command) => {
              const itemClass = [s.item, command.danger ? s.danger : ""].join(
                " ",
              );
              const itemBody = (
                <>
                  {command.leading && (
                    <span aria-hidden className={s.leading}>
                      {command.leading}
                    </span>
                  )}
                  <span>
                    <span className={s.label}>{command.label}</span>
                    {command.detail && (
                      <small className={s.detail}>{command.detail}</small>
                    )}
                  </span>
                  {command.badge && (
                    <span className={s.menuBadge} aria-hidden="true">
                      {command.badge}
                    </span>
                  )}
                  {command.trailing && (
                    <span aria-hidden="true" className={s.trailing}>
                      {command.trailing}
                    </span>
                  )}
                  {command.hasNotification && (
                    <NotificationDot size="sm" className={s.menuDot} />
                  )}
                </>
              );
              return (
                <Fragment key={command.id}>
                  {command.dividerBefore && (
                    <Menu.Separator asChild>
                      <hr className={s.divider} />
                    </Menu.Separator>
                  )}
                  <Menu.Item
                    asChild
                    disabled={command.disabled}
                    textValue={command.label}
                    onSelect={() => onCommand(command.id)}
                  >
                    {command.href && !command.disabled ? (
                      <a
                        href={command.href}
                        target="_blank"
                        rel="noopener noreferrer"
                        aria-current={command.current ? "page" : undefined}
                        className={itemClass}
                      >
                        {itemBody}
                      </a>
                    ) : (
                      <button
                        type="button"
                        aria-current={command.current ? "page" : undefined}
                        className={itemClass}
                      >
                        {itemBody}
                      </button>
                    )}
                  </Menu.Item>
                </Fragment>
              );
            })}
          </div>
          <Menu.Arrow asChild width={pointer.base} height={pointer.depth}>
            <svg aria-hidden="true" ref={marker} />
          </Menu.Arrow>
          <OverlayFrame marker={marker} />
        </Menu.Content>
      </Menu.Portal>
    </Menu.Root>
  );
}
