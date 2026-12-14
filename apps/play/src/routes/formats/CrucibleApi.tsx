import { memo, useEffect, useState } from "react";
import { ActionButton, SelectMenu, TextField, toast } from "@spellwake/ui";
import { ArrowRight, Copy, Search } from "@spellwake/ui/icons";
import type { useCrucibleManifest } from "../../data/crucible-manifest";
import * as s from "./crucible-api.css";

type Api = ReturnType<typeof useCrucibleManifest>;
const fields = [
  { value: "all", label: "Full response" },
  { value: "data.activeBlocks", label: "Sets and rotation dates" },
  { value: "data.deckRules", label: "Format rules" },
  { value: "data.banlist.entries", label: "Banlist" },
  { value: "data.watchlist.entries", label: "Watchlist" },
  { value: "data.rotationQueue", label: "Rotation schedule" },
  { value: "data.announcements", label: "Announcements" },
  { value: "data.upcomingEvents", label: "Upcoming tournaments" },
  { value: "data.weeklyEvents", label: "Weekly schedule" },
];

// The endpoint returns the full document. Only read fields of its JSON, never evaluate an expression.
function readField(body: unknown, path: string): unknown {
  let value = body;
  if (!path.trim()) return value;
  for (const key of path
    .trim()
    .replace(/\[(\d+)\]/g, ".$1")
    .split(".")) {
    if (!value || typeof value !== "object" || !Object.hasOwn(value, key))
      return undefined;
    value = Reflect.get(value, key);
  }
  return value;
}

async function copy(value: string, label: string) {
  try {
    await navigator.clipboard.writeText(value);
    toast.success(`${label} copied.`);
  } catch {
    toast.error("Clipboard unavailable. Select the text to copy it.");
  }
}

function useCooldown(retryAt: number) {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    setNow(Date.now());
    if (retryAt <= Date.now()) return;
    const timer = window.setInterval(() => {
      const current = Date.now();
      setNow(current);
      if (current >= retryAt) window.clearInterval(timer);
    }, 1000);
    return () => window.clearInterval(timer);
  }, [retryAt]);
  return Math.max(0, Math.ceil((retryAt - now) / 1000));
}

function CopyButton({ value, label }: { value: string; label: string }) {
  const name = "Copy " + label;
  return (
    <button
      type="button"
      className={s.tool}
      title={name}
      aria-label={name}
      onClick={() => void copy(value, label)}
    >
      <Copy size={16} />
    </button>
  );
}

function RequestExample({ endpoint }: { endpoint: URL }) {
  const [js, setJs] = useState(false);
  const before = js ? "const res = await fetch(\n  " : "curl ";
  const after = js ? "\n);\nconst { data } = await res.json();" : "";
  const command = before + JSON.stringify(endpoint.href) + after;
  return (
    <section className={s.codePanel}>
      <div className={s.codeHeading}>
        <h3>Request</h3>
        <CopyButton value={command} label="request" />
      </div>
      <div className={s.languages}>
        <button type="button" aria-pressed={!js} onClick={() => setJs(false)}>
          cURL
        </button>
        <button type="button" aria-pressed={js} onClick={() => setJs(true)}>
          JavaScript
        </button>
      </div>
      <pre className={s.output}>
        <code>
          {before}
          <span className={s.literal}>
            "{endpoint.origin}
            <wbr />
            {endpoint.pathname}"
          </span>
          {after}
        </code>
      </pre>
      <dl className={s.metadata}>
        <dt>Authentication</dt>
        <dd>None</dd>
        <dt>Rate limit</dt>
        <dd>1 request / min per IP</dd>
      </dl>
    </section>
  );
}

const JsonOutput = memo(function JsonOutput({ json }: { json: string }) {
  // JSON.stringify returns escaped strings, so strings containing braces or colons stay intact.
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

export function CrucibleApi({ api }: { api: Api }) {
  const [field, setField] = useState("");
  const [filtering, setFiltering] = useState(false);
  const customPath =
    field !== "" && !fields.some((option) => option.value === field);
  const seconds = useCooldown(api.retryAt);
  const endpoint = new URL(api.apiEndpoint, window.location.origin);
  const value = readField(
    api.body ?? { status: "success", data: api.manifest },
    field,
  );
  const json = JSON.stringify(value, null, 2);
  const ok = api.status === 200;
  const status = api.pending
    ? "Sending…"
    : ok
      ? "200 OK"
      : api.status === 429
        ? "429"
        : api.status
          ? "HTTP " + api.status
          : "Offline";
  return (
    <section className={s.api}>
      <p>
        Get the current season, legal sets, rules, card lists, rotation,
        announcements and upcoming tournaments. Event start times are in UTC.
      </p>
      <div className={s.request}>
        <strong>GET</strong>
        <code title={endpoint.href}>{endpoint.pathname}</code>
        <CopyButton value={endpoint.href} label="URL" />
        <ActionButton
          emphasis="primary"
          treatment="compact-form"
          pending={api.pending}
          disabled={seconds > 0}
          onClick={() => void api.refresh()}
          title={
            seconds
              ? "The page already requested the format. You can retry when the timer ends."
              : "Send request"
          }
        >
          {seconds ? (
            (ok ? "Try it · " : "Retry in ") + seconds + "s"
          ) : (
            <>
              Try it <ArrowRight size={14} />
            </>
          )}
        </ActionButton>
      </div>
      <div className={s.examples}>
        <RequestExample endpoint={endpoint} />
        <section className={s.codePanel}>
          <div className={s.codeHeading}>
            <h3>Response</h3>
            <span role="status" className={s.status} data-ok={ok}>
              {status}
            </span>
            <button
              type="button"
              className={s.tool}
              title="Filter response"
              aria-label="Filter response"
              aria-expanded={filtering}
              onClick={() => {
                setFiltering(!filtering);
                setField("");
              }}
            >
              <Search size={16} />
            </button>
            {value !== undefined && <CopyButton value={json} label="JSON" />}
          </div>
          {filtering && (
            <div className={s.filters}>
              <SelectMenu
                label="Response section"
                size="compact"
                options={
                  customPath
                    ? [
                        ...fields,
                        {
                          value: "custom",
                          label: "Custom path",
                          disabled: true,
                        },
                      ]
                    : fields
                }
                value={customPath ? "custom" : field || "all"}
                onValueChange={(key) => setField(key === "all" ? "" : key)}
              />
              <TextField
                label="JSON path"
                hideLabel
                placeholder="data.banlist.entries[0]"
                autoComplete="off"
                spellCheck={false}
                value={field}
                onValueChange={setField}
                type="search"
                {...(value === undefined && { error: "No matching field." })}
              />
            </div>
          )}
          {!ok && (
            <div className={s.notice}>
              {api.status === 429 ? "Rate limited. " : ""}
              {api.body ? "Last successful response" : "Bundled example"}
            </div>
          )}
          {value !== undefined && (
            <pre
              className={s.output}
              key={field}
              tabIndex={0}
              aria-label="JSON response"
            >
              <code>
                <JsonOutput json={json} />
              </code>
            </pre>
          )}
        </section>
      </div>
    </section>
  );
}
