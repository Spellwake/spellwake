type Settings = Record<string, string | undefined>;
type Stage = "dev" | "prod";
const fields = [
  "SPELLWAKE_STRIPE_SECRET_KEY",
  "SPELLWAKE_STRIPE_ACCOUNT_ID",
  "SPELLWAKE_STRIPE_WEBHOOK_SECRET",
  "SPELLWAKE_STRIPE_SUCCESS_URL",
  "SPELLWAKE_STRIPE_CANCEL_URL",
  "SPELLWAKE_PAYMENT_EVIDENCE_BUCKET",
] as const;
const prices = "SPELLWAKE_STRIPE_PRICES";

/** Only the API receives payment settings. Never forward the full Infisical folder. */
export function stripeSettings(
  env: Settings,
  stage: Stage,
): Record<string, string> {
  const settings: Record<string, string> = {};
  for (const key of fields) {
    const value = env[key];
    if (!value || /[\r\n]/.test(value))
      throw new Error(`Missing or invalid ${key} in ${stage}.`);
    settings[key] = value;
  }
  const prefix =
    stage === "prod"
      ? /^(?:sk|rk)_live_[a-zA-Z0-9_]+$/
      : /^(?:sk|rk)_test_[a-zA-Z0-9_]+$/;
  if (!prefix.test(settings.SPELLWAKE_STRIPE_SECRET_KEY ?? "")) {
    throw new Error(
      `Refusing Stripe credentials for the wrong mode in ${stage}.`,
    );
  }
  if (
    !settings.SPELLWAKE_STRIPE_ACCOUNT_ID?.startsWith("acct_") ||
    !settings.SPELLWAKE_STRIPE_WEBHOOK_SECRET?.startsWith("whsec_")
  ) {
    throw new Error("Invalid Stripe account or webhook configuration.");
  }
  for (const key of [
    "SPELLWAKE_STRIPE_SUCCESS_URL",
    "SPELLWAKE_STRIPE_CANCEL_URL",
  ]) {
    if (!settings[key]?.startsWith("https://"))
      throw new Error(`Invalid ${key}.`);
  }
  if (env[prices]) {
    try {
      const map = JSON.parse(env[prices]);
      if (
        !map ||
        typeof map !== "object" ||
        Array.isArray(map) ||
        Object.values(map).some(
          (v) => typeof v !== "string" || !v.startsWith("price_"),
        )
      ) {
        throw new Error();
      }
      settings[prices] = JSON.stringify(map);
    } catch {
      throw new Error("Invalid Stripe price map.");
    }
  }
  return settings;
}

export function infisicalStripe(
  stage: Stage,
  projectId: string,
  profile?: string,
) {
  const cli = Bun.which("infisical");
  if (!cli)
    throw new Error("Install the Infisical CLI to load Stripe settings.");
  const result = Bun.spawnSync(
    [
      cli,
      "secrets-manager",
      "secrets",
      "get",
      "--projectId",
      projectId,
      "--env",
      stage,
      "--path",
      "/spellwake/payments",
      "--output",
      "json",
      "--silent",
      ...(profile ? ["--profile", profile] : []),
    ],
    { stdin: "ignore", stdout: "pipe", stderr: "pipe", timeout: 20_000 },
  );
  if (result.exitCode !== 0)
    throw new Error(
      `Could not read Infisical ${stage} /spellwake/payments. Check your CLI login.`,
    );
  let entries: { secretKey: string; secretValue: string }[];
  try {
    entries = JSON.parse(result.stdout.toString());
    if (!Array.isArray(entries)) throw new Error();
  } catch {
    throw new Error("Unexpected Infisical response.");
  }
  return stripeSettings(
    Object.fromEntries(entries.map((r) => [r.secretKey, r.secretValue])),
    stage,
  );
}

/** Opt into Infisical with the local project binding. Keep other contributors' offline startup intact. */
export function configureLocalStripe(env: Record<string, string>) {
  const project = env.SPELLWAKE_INFISICAL_PROJECT_ID;
  if (!project && !env.SPELLWAKE_STRIPE_SECRET_KEY) return false;
  if (
    env.SPELLWAKE_STRIPE_FIXTURE_BASE_URL ||
    env.SPELLWAKE_STRIPE_ALLOW_LOCAL_FIXTURE
  ) {
    throw new Error("Stripe fixtures belong in the isolated test harness.");
  }
  const settings = project
    ? infisicalStripe("dev", project, env.SPELLWAKE_INFISICAL_PROFILE)
    : stripeSettings(env, "dev");
  delete env[prices];
  Object.assign(env, settings);
  return true;
}

/** Stripe webhooks cannot reach localhost. Ask the API to verify sandbox purchases directly. */
export function pollLocalStripe(origin: string, secret: string) {
  let busy = false;
  return setInterval(async () => {
    if (busy) return;
    busy = true;
    try {
      const response = await fetch(`${origin}/v1/internal/reconcile`, {
        method: "POST",
        redirect: "error",
        signal: AbortSignal.timeout(25_000),
        headers: {
          "Content-Type": "application/json",
          "x-spellwake-reconcile": secret,
        },
        body: JSON.stringify({ domains: ["stripe"] }),
      });
      await response.body?.cancel();
      if (!response.ok)
        console.warn(`[api] Stripe reconcile HTTP ${response.status}`);
    } catch {
      console.warn("[api] Stripe reconciliation unavailable.");
    } finally {
      busy = false;
    }
  }, 20_000);
}
