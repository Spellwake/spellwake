import type { InputHTMLAttributes, ReactElement, ReactNode } from "react";
import * as s from "./obsidian.css";

export interface ObsidianInputProps
  extends Omit<InputHTMLAttributes<HTMLInputElement>, "size"> {
  leadingIcon?: ReactNode;
  shortcut?: string;
  shellClassName?: string;
}

/**
 * Recessed frosted obsidian input field with optional icon and keycap hint.
 */
export function ObsidianInput({
  leadingIcon,
  shortcut,
  shellClassName,
  className,
  ...rest
}: ObsidianInputProps): ReactElement {
  return (
    <label className={[s.inputShell, shellClassName].filter(Boolean).join(" ")}>
      {leadingIcon}
      <input
        className={[s.inputField, className].filter(Boolean).join(" ")}
        {...rest}
      />
      {shortcut && (
        <kbd className={s.keycap} aria-hidden="true">
          {shortcut}
        </kbd>
      )}
    </label>
  );
}
