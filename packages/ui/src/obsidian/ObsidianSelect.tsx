import type { ReactElement } from "react";
import * as Select from "@radix-ui/react-select";
import { ChevronDown } from "lucide-react";
import * as s from "./obsidian.css";
import { obsidianBrassTheme } from "./tokens.css";

export interface ObsidianSelectOption {
  value: string;
  label: string;
}

export interface ObsidianSelectProps {
  value: string;
  onValueChange: (value: string) => void;
  options: readonly ObsidianSelectOption[];
  /** Quiet inline prefix inside the trigger (e.g. "Format:"). */
  prefix?: string;
  ariaLabel: string;
  disabled?: boolean;
}

/**
 * Accessible Radix Select skinned in frosted obsidian glass with sculpted brass
 * active selection indicator.
 */
export function ObsidianSelect({
  value,
  onValueChange,
  options,
  prefix,
  ariaLabel,
  disabled = false,
}: ObsidianSelectProps): ReactElement {
  return (
    <Select.Root value={value} onValueChange={onValueChange} disabled={disabled}>
      <Select.Trigger className={s.selectTrigger} aria-label={ariaLabel}>
        <span>
          {prefix && <span className={s.selectPrefix}>{prefix}</span>}
          <Select.Value />
        </span>
        <Select.Icon asChild>
          <ChevronDown size={16} aria-hidden="true" />
        </Select.Icon>
      </Select.Trigger>
      <Select.Portal>
        <Select.Content
          className={`${obsidianBrassTheme} ${s.selectContent}`}
          position="popper"
          sideOffset={6}
        >
          <Select.Viewport>
            {options.map((option) => (
              <Select.Item
                key={option.value}
                value={option.value}
                className={s.selectItem}
              >
                <span className={s.selectDotSlot} aria-hidden="true">
                  <Select.ItemIndicator>
                    <span className={s.selectDot} />
                  </Select.ItemIndicator>
                </span>
                <Select.ItemText>{option.label}</Select.ItemText>
              </Select.Item>
            ))}
          </Select.Viewport>
        </Select.Content>
      </Select.Portal>
    </Select.Root>
  );
}
