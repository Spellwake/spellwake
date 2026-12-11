// Run with Bun from the repo root. By default this only verifies the live account.
// --stage stores settings for the next Fly API release without restarting Machines.
import { readDotEnvFile } from "./dev-local.ts";
import { infisicalStripe } from "./stripe-settings.ts";

export function flyInput(settings: Record<string, string>) {
  return Object.entries({
    ...settings,
    SPELLWAKE_STRIPE_PRICES: settings.SPELLWAKE_STRIPE_PRICES ?? "{}",
  })
    .map(([name, value]) => {
      if (/[\r\n']/.test(value)) throw new Error("Invalid Fly secret format.");
      return `${name}='${value}'\n`;
    })
    .join("");
}

async function main() {
  const args = Bun.argv.slice(2);
  if (args.length && (args.length !== 1 || args[0] !== "--stage"))
    throw new Error("Usage: bun scripts/stage-stripe.ts [--stage]");
  const env = {
    ...readDotEnvFile("services/application/.env.local"),
    ...process.env,
  };
  const project = env.SPELLWAKE_INFISICAL_PROJECT_ID;
  if (!project) throw new Error("Set SPELLWAKE_INFISICAL_PROJECT_ID.");
  const settings = infisicalStripe(
    "prod",
    project,
    env.SPELLWAKE_INFISICAL_PROFILE,
  );
  const get = async (path: string) => {
    const response = await fetch("https://api.stripe.com/v1/" + path, {
      headers: {
        Authorization: "Bearer " + settings.SPELLWAKE_STRIPE_SECRET_KEY,
        "Stripe-Version": "2026-10-28.endive",
      },
      redirect: "error",
      signal: AbortSignal.timeout(15000),
    });
    if (!response.ok)
      throw new Error(`Stripe preflight failed (HTTP ${response.status}).`);
    return (await response.json()) as Record<string, unknown>;
  };
  const account = await get("account");
  if (
    account.id !== settings.SPELLWAKE_STRIPE_ACCOUNT_ID ||
    account.charges_enabled !== true
  )
    throw new Error("Live merchant mismatch or charges disabled.");
  const prices: Record<string, string> = JSON.parse(
    settings.SPELLWAKE_STRIPE_PRICES ?? "{}",
  );
  for (const id of Object.values(prices)) {
    const price = await get(
      "prices/" + encodeURIComponent(id) + "?expand[]=product",
    );
    const product = price.product as Record<string, unknown> | undefined;
    if (
      price.livemode !== true ||
      price.active !== true ||
      price.type !== "one_time" ||
      !product?.tax_code ||
      product.active !== true ||
      price.tax_behavior !== "inclusive"
    )
      throw new Error("Invalid live cosmetic price.");
  }
  console.log("Live account and mapped cosmetic prices verified.");
  if (!args.length) return;
  const executable = Bun.which("flyctl");
  if (!executable) throw new Error("Install flyctl and sign in.");
  const result = Bun.spawnSync(
    [executable, "secrets", "import", "--app", "spellwake-api", "--stage"],
    {
      stdin: Buffer.from(flyInput(settings)),
      stdout: "pipe",
      stderr: "pipe",
      timeout: 30000,
    },
  );
  if (result.exitCode !== 0)
    throw new Error(
      "Fly staging failed. Check flyctl access to spellwake-api.",
    );
  console.log("Stripe settings staged for the next spellwake-api release.");
}

if (import.meta.main) await main();
