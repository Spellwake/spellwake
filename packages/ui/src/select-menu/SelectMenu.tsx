import type { ReactNode } from "react";
import * as Select from "@radix-ui/react-select";
import { Check, ChevronDown } from "../icons";
import * as s from "../controls.css";
import { designPixels } from "../design-pixels";

export interface SelectOption {
  value: string;
  label: string;
  /** Optional leading icon rendered in the option row and in the trigger when selected. */
  leading?: ReactNode;
  disabled?: boolean;
}
export interface SelectMenuProps {
  label: string;
  leadingIcon?: ReactNode;
  valuePrefix?: string;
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
  ...props
}: SelectMenuProps) {
  const selectedOption = options.find((option) => option.value === props.value);
  const triggerLeading = selectedOption?.leading ?? leadingIcon;
  const usesOptionLeading = selectedOption?.leading !== undefined;

  return (
    <Select.Root {...props}>
      <Select.Trigger aria-label={label} className={s.trigger}>
        {triggerLeading || valuePrefix ? (
          <span
            className={s.triggerLabel}
            style={{ display: "inline-flex", alignItems: "center", gap: "0.5em" }}
          >
            {triggerLeading && (
              <span
                aria-hidden="true"
                className={s.icon}
                style={{
                  opacity: usesOptionLeading ? 1 : 0.72,
                  flexShrink: 0,
                }}
              >
                {triggerLeading}
              </span>
            )}
            {valuePrefix}
            <Select.Value />
          </span>
        ) : (
          <Select.Value />
        )}
        <Select.Icon className={s.caret}>
          <ChevronDown size={designPixels(20)} aria-hidden="true" />
        </Select.Icon>
      </Select.Trigger>
      <Select.Portal>
        <Select.Content
          position="popper"
          align="start"
          sideOffset={5}
          collisionPadding={8}
          className={s.popup}
        >
          <Select.Viewport className={s.viewport}>
            {options.map((option) => (
              <Select.Item
                key={option.value}
                value={option.value}
                disabled={option.disabled ?? false}
                className={s.option}
              >
                {option.leading ? (
                  <span
                    style={{
                      display: "inline-flex",
                      alignItems: "center",
                      gap: "0.5em",
                    }}
                  >
                    <span
                      aria-hidden="true"
                      className={s.icon}
                      style={{ flexShrink: 0 }}
                    >
                      {option.leading}
                    </span>
                    <Select.ItemText>{option.label}</Select.ItemText>
                  </span>
                ) : (
                  <Select.ItemText>{option.label}</Select.ItemText>
                )}
                <Select.ItemIndicator className={s.caret}>
                  <Check size={designPixels(20)} aria-hidden="true" />
                </Select.ItemIndicator>
              </Select.Item>
            ))}
          </Select.Viewport>
        </Select.Content>
      </Select.Portal>
    </Select.Root>
  );
}
