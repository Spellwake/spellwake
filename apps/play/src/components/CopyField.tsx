import { useState, useEffect } from "react";
import { TextField, toast } from "@spellwake/ui";
import { Check, Copy, RotateCw } from "@spellwake/ui/icons";
import * as s from "./copy-field.css";
export function CopyField({
  id,
  label,
  value,
  onRetry,
}: {
  id?: string;
  label: string;
  value: string;
  onRetry?: (() => void) | undefined;
}) {
  const [copied, setCopied] = useState(false);
  async function copy() {
    if (!value) return;
    try {
      await navigator.clipboard.writeText(value);
      setCopied(true);
    } catch {
      toast.error("Select the text and copy it manually.");
    }
  }
  useEffect(() => {
    if (!copied) return;
    const timer = window.setTimeout(() => setCopied(false), 1800);
    return () => clearTimeout(timer);
  }, [copied]);

  const action = onRetry ? "Retry" : copied ? "Copied" : "Copy " + label.toLowerCase();
  const Icon = onRetry ? RotateCw : copied ? Check : Copy;
  return (
    <TextField
      {...(id ? { id } : {})}
      label={label}
      hideLabel
      readOnly
      value={value}
      onValueChange={() => {}}
      onFocus={(e) => e.currentTarget.select()}
      onClick={(e) => e.currentTarget.select()}
      placeholder={onRetry ? "Link unavailable" : "Loading…"}
      trailing={
        <button
          type="button"
          className={s.copyButton}
          aria-label={action}
          title={action}
          disabled={!onRetry && !value}
          onClick={onRetry ?? copy}
        >
          <Icon size={17} aria-hidden="true" />
        </button>
      }
    />
  );
}
