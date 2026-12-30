import { memo, useState } from "react";
import { ActionButton, Dialog, toast } from "@spellwake/ui";
import { ArrowRight, Copy } from "@spellwake/ui/icons";
import type { Pool } from "./pool-data";
import { usePublicFormat } from "./public-format-data";
import * as s from "./format-api.css";

async function copyText(value: string, label: string) {
  try {
    await navigator.clipboard.writeText(value);
    toast.success(`${label.charAt(0).toUpperCase()}${label.slice(1)} copied.`);
  } catch {
    toast.error("Clipboard unavailable. Select the text to copy it.");
  }
}

function CopyButton({ value, label }: { value: string; label: string }) {
  const name = `Copy ${label}`;
  return (
    <button
      type="button"
      className={s.tool}
      title={name}
      aria-label={name}
      onClick={() => void copyText(value, label)}
    >
      <Copy size={15} />
    </button>
  );
}

const REQUEST_EXAMPLES = [
  { language: "cURL", before: "curl ", after: "" },
  {
    language: "JavaScript",
    before: "const res = await fetch(\n  ",
    after: "\n);\nconst { data } = await res.json();",
  },
  {
    language: "Python",
    before: "import json\nfrom urllib import request\n\nurl = ",
    after:
      '\nwith request.urlopen(\n    url, timeout=15\n) as res:\n    data = json.load(res)["data"]',
  },
] as const;

const JsonOutput = memo(function JsonOutput({ json }: { json: string }) {
  const tokens = json.split(/("(?:[^"\\]|\\.)*")/g);
  return (
    <>
      {tokens.map((part, i) =>
        i % 2 === 0 ? (
          part
        ) : (
          <span
            key={i}
            className={tokens[i + 1]?.startsWith(":") ? s.property : s.literal}
          >
            {part}
          </span>
        ),
      )}
    </>
  );
});

export function FormatApiPanel({
  code,
  fallbackPool,
}: {
  code: string;
  fallbackPool?: Pool | null;
}) {
  const [exampleIndex, setExampleIndex] = useState(0);
  const lookup = usePublicFormat(code, Boolean(code));
  const example = REQUEST_EXAMPLES[exampleIndex] ?? REQUEST_EXAMPLES[0];
  const endpoint = new URL(lookup.endpoint);
  const command = example.before + JSON.stringify(endpoint.href) + example.after;

  const fallbackBody = fallbackPool
    ? {
        status: "success",
        data: {
          code: fallbackPool.code,
          name: fallbackPool.name,
          version: 1,
          rules: fallbackPool.rules,
          count: fallbackPool.count,
          history: [],
        },
      }
    : null;

  const body = lookup.rawBody ?? fallbackBody;
  const json = body ? JSON.stringify(body, null, 2) : "{\n  // Loading...\n}";
  const ok = lookup.httpStatus === 200;
  const statusLabel = lookup.isFetching
    ? "Sending…"
    : ok
      ? "200 OK"
      : lookup.httpStatus
        ? `HTTP ${lookup.httpStatus}`
        : null;

  return (
    <section className={s.api}>
      <p className={s.intro}>
        Fetch this format’s rules, version history, and eligible card names
        using only its code. No account or API key required.
      </p>
      <div className={s.request}>
        <span className={s.method}>GET</span>
        <code className={s.endpointPath} title={endpoint.href}>
          {endpoint.pathname}
        </code>
        <CopyButton value={endpoint.href} label="URL" />
        <div className={s.tryButton}>
          <ActionButton
            emphasis="primary"
            treatment="compact-form"
            pending={lookup.isFetching}
            onClick={() => void lookup.refetch()}
          >
            Try it <ArrowRight size={13} />
          </ActionButton>
        </div>
      </div>
      <div className={s.examples}>
        <section className={s.codePanel}>
          <div className={s.codeHeading}>
            <h3>Request</h3>
            <CopyButton value={command} label="request" />
          </div>
          <div className={s.languages}>
            {REQUEST_EXAMPLES.map((option, idx) => (
              <button
                key={option.language}
                type="button"
                aria-pressed={idx === exampleIndex}
                onClick={() => setExampleIndex(idx)}
              >
                {option.language}
              </button>
            ))}
          </div>
          <pre
            key={example.language}
            className={s.output}
            tabIndex={0}
            aria-label={`${example.language} request`}
          >
            <code>
              {example.before}
              <span className={s.literal}>
                "{endpoint.origin}
                <wbr />
                {endpoint.pathname}"
              </span>
              {example.after}
            </code>
          </pre>
          <dl className={s.metadata}>
            <dt>Auth</dt>
            <dd>None (code only)</dd>
            <dt>Query</dt>
            <dd>?version=1 &amp; ?offset=0 (500/page)</dd>
            <dt>Rate limit</dt>
            <dd>20 req / min per IP</dd>
          </dl>
        </section>
        <section className={s.codePanel}>
          <div className={s.codeHeading}>
            <h3>Response</h3>
            {statusLabel && (
              <span role="status" className={s.status} data-ok={ok}>
                {statusLabel}
              </span>
            )}
            <CopyButton value={json} label="JSON" />
          </div>
          <pre
            className={s.output}
            tabIndex={0}
            aria-label="JSON response"
          >
            <code>
              <JsonOutput json={json} />
            </code>
          </pre>
        </section>
      </div>
    </section>
  );
}

export function FormatApiDialog({
  open,
  pool,
  onClose,
}: {
  open: boolean;
  pool: Pool | null;
  onClose: () => void;
}) {
  if (!open || !pool) return null;
  return (
    <Dialog
      open
      title={`${pool.name} API`}
      size="wide"
      onClose={onClose}
    >
      <FormatApiPanel code={pool.code} fallbackPool={pool} />
    </Dialog>
  );
}
