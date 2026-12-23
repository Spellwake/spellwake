// Run from the project root with the standard local catalogue cache and Play on 6204.
// cargo build --locked --manifest-path services/application/Cargo.toml --profile dev-fast --features isolated-browser-tests --bin application_api
// bun scripts/interaction-lab.ts [--prepare | --resume <lab directory>] [--without-developer-tools]
// The optional flag selects a separate loopback port outside the developer route allowlist.
// For that case use SPELLWAKE_TEST_API_PORT=18110 and verify-compound-casting.mjs developer-off.
// In another shell use SPELLWAKE_TEST_API_PORT=18109 and SPELLWAKE_TEST_SUPABASE_PORT=47481.
// Only the new, randomly named project is seeded. Resume never resets an existing game.
import {
  cpSync,
  mkdtempSync,
  readFileSync,
  writeFileSync,
  existsSync,
} from "node:fs";
import { join, resolve } from "node:path";
import { tmpdir } from "node:os";
import { randomUUID } from "node:crypto";
import {
  buildApiEnvironment,
  discoverNativeRuntimeAssets,
  parseSupabaseStatusJson,
  NATIVE_ARTIFACT_BUCKET,
} from "./dev-local.ts";
import { DEFAULT_SNAPSHOT_PATH, restoreCatalog } from "./local-reset.ts";

const base = "http://127.0.0.1:47481";


export function isolatedConfig(template: string, project: string) {
  if (!/^spellwake-audit-[a-f0-9]{8,24}$/.test(project))
    throw Error("Unexpected project ID");
  const remapped = template
    .replace(
      /^project_id = "spellwake-application-local"\r?$/m,
      'project_id = "' + project + '"',
    )
    .replace(/^(port|shadow_port) = 5543([0-4])\r?$/gm, "$1 = 4748$2");
  if (
    !remapped.includes('project_id = "' + project + '"') ||
    ![0, 1, 2, 3, 4].every((i) => remapped.includes("port = 4748" + i)) ||
    /^(port|shadow_port) = 5543/m.test(remapped)
  )
    throw Error("Unexpected local port layout");
  return remapped;
}

function run(cmd: string[], input?: Buffer) {
  const result = Bun.spawnSync(cmd, {
    stdin: input ?? "ignore",
    stdout: "pipe",
    stderr: "pipe",
  });
  if (result.exitCode !== 0)
    throw Error(
      "Failed " + cmd.slice(0, 3).join(" ") + " (exit " + result.exitCode + ")",
    );
  return result.stdout.toString();
}

async function main(args: string[]) {
  const disabled = args.at(-1) === "--without-developer-tools";
  if (disabled) args = args.slice(0, -1);
  const bind = disabled ? "127.0.0.1:18110" : "127.0.0.1:18109";
  const resume = args.length === 2 && args[0] === "--resume";
  const prepare = args.length === 1 && args[0] === "--prepare";
  if (!prepare && !resume && args.length)
    throw Error("Expected --prepare, --resume <lab directory> or no arguments");
  const application = resolve(import.meta.dir, "../services/application");
  // Windows can lock the standard executable while a different dev game runs.
  // The lab can use Cargo's freshly linked, hashed executable in that profile.
  const artifact = process.env.SPELLWAKE_LAB_ARTIFACT;
  if (artifact && !/^application_api-[0-9a-f]{16}(?:\.exe)?$/.test(artifact))
    throw Error("Expected a Cargo application_api artifact name");
  const binary = join(
    application,
    "target/dev-fast",
    artifact
      ? join("deps", artifact)
      : process.platform === "win32"
        ? "application_api.exe"
        : "application_api",
  );
  const assets = discoverNativeRuntimeAssets();
  if (
    !assets?.commanderManifestPath ||
    !assets.commanderManifestSha256 ||
    !existsSync(binary) ||
    (!resume && !existsSync(DEFAULT_SNAPSHOT_PATH))
  ) {
    throw Error(
      "A dev-fast isolated-browser-tests binary, Commander release and cached catalogue seed are required",
    );
  }
  const capabilities = Bun.spawnSync([binary, "--check-interaction-lab"], {
    env: {},
    stdout: "pipe",
    stderr: "pipe",
  });
  if (!capabilities.success || capabilities.stdout.toString().trim() !== "interaction-lab-v1") {
    throw Error(
      "Rebuild the lab service with cargo build --locked --manifest-path services/application/Cargo.toml --profile dev-fast --features isolated-browser-tests --bin application_api",
    );
  }
  const dir = resume
    ? resolve(args[1]!)
    : mkdtempSync(join(tmpdir(), "spellwake-interaction-"));
  const origin = join(application, "supabase");
  const lab = join(dir, "supabase");
  const config = join(lab, "config.toml");
  const project = resume
    ? (readFileSync(config, "utf8").match(/^project_id = "([^"]+)"/m)?.[1] ??
      "")
    : // The CLI truncates project IDs to 40 characters for container names.
      "spellwake-audit-" + randomUUID().replaceAll("-", "").slice(0, 24);
  const expected = isolatedConfig(
    readFileSync(join(origin, "config.toml"), "utf8"),
    project,
  );
  console.log("Lab directory", dir, "project", project);
  if (resume) {
    if (
      readFileSync(config, "utf8").replaceAll("\r", "").trim() !==
      expected.replaceAll("\r", "").trim()
    )
      throw Error("Lab configuration does not match");
  } else {
    for (const sub of ["migrations", "templates", "local"])
      cpSync(join(origin, sub), join(lab, sub), { recursive: true });
    writeFileSync(config, expected, { flag: "wx" });
    run(["bun", "x", "supabase", "start", "--workdir", dir]);
  }
  const status = run([
    "bun",
    "x",
    "supabase",
    "status",
    "--workdir",
    dir,
    "-o",
    "json",
  ]);
  const keys = parseSupabaseStatusJson(status);
  const container = "supabase_db_" + project;
  if (
    !keys ||
    JSON.parse(status).API_URL !== base ||
    !run(["docker", "port", container, "5432"])
      .split(/\r?\n/)
      .some((line) => line.endsWith(":47482"))
  )
    throw Error("Expected an isolated local database");
  if (!resume) {
    const psql = [
      "docker",
      "exec",
      "-i",
      container,
      "psql",
      "-X",
      "-U",
      "postgres",
      "-d",
      "postgres",
      "-v",
      "ON_ERROR_STOP=1",
      "-At",
    ];
    if (
      run(
        psql,
        Buffer.from(
          "select (select count(*) from app.match)+(select count(*) from auth.users);",
        ),
      ).trim() !== "0"
    )
      throw Error("Refusing to seed a populated stack");
    if (!(await restoreCatalog(DEFAULT_SNAPSHOT_PATH, container)))
      throw Error("Catalogue restore failed");
    run(
      psql,
      Buffer.from(
        "insert into storage.buckets(id,name,public) values ('" +
          NATIVE_ARTIFACT_BUCKET +
          "','" +
          NATIVE_ARTIFACT_BUCKET +
          "',false) on conflict do nothing;",
      ),
    );
    run(psql, readFileSync(join(lab, "local/developer-tools.sql")));
  }
  if (prepare) return 0;
  const { env } = buildApiEnvironment({
    baseEnv: {
      SPELLWAKE_API_BIND: bind,
      SPELLWAKE_SUPABASE_URL: base,
      SPELLWAKE_AUTH_ISSUER: base + "/auth/v1",
    },
    dotEnv: {},
    supabaseKeys: keys,
    codexCliPath: null,
    codexHomePath: null,
    nativeAssets: {
      ...assets,
      constructedManifestPath: null,
      constructedManifestSha256: null,
    },
    options: { isNativeEnabled: true, isAiEnabled: false },
  });
  console.log("Running Commander lab at", bind, "with Supabase at", base);
  const child = Bun.spawn([binary], {
    env,
    stdout: "inherit",
    stderr: "inherit",
  });
  process.on("SIGINT", () => child.kill());
  process.on("SIGTERM", () => child.kill());
  return await child.exited;
}
if (import.meta.main) process.exitCode = await main(process.argv.slice(2));
