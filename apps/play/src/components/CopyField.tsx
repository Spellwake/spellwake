import { useState, useEffect } from "react";
import { ActionButton, TextField, toast } from "@spellwake/ui";
import { Check, Copy } from "@spellwake/ui/icons";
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

  return (
    <div className={s.row}>
      <div className={s.fill}>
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
        />
      </div>
      {onRetry ? (
        <ActionButton treatment="form" onClick={onRetry}>
          Retry
        </ActionButton>
      ) : (
        <ActionButton
          treatment="form"
          emphasis="primary"
          className={s.copyButton}
          disabled={!value}
          icon={copied ? <Check size={16} /> : <Copy size={16} />}
          onClick={() => void copy()}
        >
          <span className={s.copyLabel}>
            <span
              className={s.copyText}
              data-hidden={copied ? "true" : undefined}
              aria-hidden={copied || undefined}
            >
              Copy
            </span>
            <span
              className={s.copyText}
              data-hidden={!copied ? "true" : undefined}
              aria-hidden={!copied || undefined}
            >
              Copied
            </span>
          </span>
        </ActionButton>
      )}
    </div>
  );
}
