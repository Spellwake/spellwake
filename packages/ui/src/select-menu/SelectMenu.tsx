import { Fragment, useCallback, useState, type ReactNode } from "react";
import * as Select from "@radix-ui/react-select";
import { Check, ChevronDown } from "../icons";
import * as s from "../controls.css";
import { designPixels } from "../design-pixels";

export interface SelectOption {
  value: string;
  label: string;
  /** Optional leading icon rendered in the option row and in the trigger when selected. */
  leading?: ReactNode;
  /** Optional hairline divider rendered immediately above this option in the menu. */
  dividerBefore?: boolean;
  disabled?: boolean;
}
export interface SelectMenuProps {
  label: string;
  leadingIcon?: ReactNode;
  valuePrefix?: string;
  size?: "default" | "compact";
  value: string;
  options: readonly SelectOption[];
  onValueChange: (value: string) => void;
  disabled?: boolean;
  defaultOpen?: boolean;
  name?: string;
}

export function SelectMenu({
  label,
  options,
  leadingIcon,
  valuePrefix,
  size = "default",
  ...props
}: SelectMenuProps) {
  const selectedOption = options.find((option) => option.value === props.value);
  const triggerLeading = selectedOption?.leading ?? leadingIcon;
  const usesOptionLeading = selectedOption?.leading !== undefined;
  const isCompact = size === "compact";
  const [portalContainer, setPortalContainer] = useState<HTMLElement | null>(
    null,
  );
  const setTriggerNode = useCallback((node: HTMLButtonElement | null) => {
    setPortalContainer(node?.closest("dialog") ?? null);
  }, []);

  return (
    <Select.Root {...props}>
      <Select.Trigger
        ref={setTriggerNode}
        aria-label={label}
        className={s.trigger}
        data-size={isCompact ? "compact" : undefined}
        title={selectedOption?.label}
      >
        {triggerLeading || valuePrefix ? (
          <span
            className={s.triggerLabel}
            style={{ display: "inline-flex", alignItems: "center", gap: "0.5em" }}
          >
            {triggerLeading && (
              <span
                aria-hidden="true"
                className={s.icon}
                data-size={isCompact ? "compact" : undefined}
                style={{
                  opacity: usesOptionLeading ? 1 : 0.72,
                  flexShrink: 0,
                  lineHeight: 0,
                }}
              >
                {triggerLeading}
              </span>
            )}
            {valuePrefix}
            <span
              style={{
                minWidth: 0,
                overflow: "hidden",
                textOverflow: "ellipsis",
                whiteSpace: "nowrap",
              }}
            >
              <Select.Value />
            </span>
          </span>
        ) : (
          <Select.Value />
        )}
        <Select.Icon className={s.caret}>
          <ChevronDown
            size={isCompact ? designPixels(16) : designPixels(20)}
            aria-hidden="true"
          />
        </Select.Icon>
      </Select.Trigger>
      <Select.Portal container={portalContainer ?? undefined}>
        <Select.Content
          position="popper"
          align="start"
          sideOffset={5}
          collisionPadding={10}
          collisionBoundary={portalContainer ?? undefined}
          className={s.popup}
        >
          <Select.Viewport className={s.viewport}>
            {options.map((option) => (
              <Fragment key={option.value}>
                {option.dividerBefore && (
                  <Select.Separator
                    className={s.dividerLineHorizontal}
                    style={{ marginBlock: "5px" }}
                  />
                )}
                <Select.Item
                  value={option.value}
                  disabled={option.disabled ?? false}
                  className={s.option}
                  data-size={isCompact ? "compact" : undefined}
                  title={option.label}
                >
                  {option.leading ? (
                    <span
                      style={{
                        display: "flex",
                        flex: "1 1 auto",
                        alignItems: "center",
                        gap: "0.55em",
                        minWidth: 0,
                        overflow: "hidden",
                        whiteSpace: "nowrap",
                      }}
                    >
                      <span
                        aria-hidden="true"
                        className={s.icon}
                        data-size={isCompact ? "compact" : undefined}
                        style={{
                          flexShrink: 0,
                          lineHeight: 0,
                        }}
                      >
                        {option.leading}
                      </span>
                      <span
                        style={{
                          minWidth: 0,
                          flex: "1 1 auto",
                          overflow: "hidden",
                          textOverflow: "ellipsis",
                          whiteSpace: "nowrap",
                        }}
                      >
                        <Select.ItemText>{option.label}</Select.ItemText>
                      </span>
                    </span>
                  ) : (
                    <Select.ItemText>{option.label}</Select.ItemText>
                  )}
                  <Select.ItemIndicator className={s.caret}>
                    <Check
                      size={isCompact ? designPixels(15) : designPixels(20)}
                      aria-hidden="true"
                    />
                  </Select.ItemIndicator>
                </Select.Item>
              </Fragment>
            ))}
          </Select.Viewport>
        </Select.Content>
      </Select.Portal>
    </Select.Root>
  );
}
