/**
 * Shared Playwright E2E harness for Spellwake domain browser qualification scripts.
 *
 * Manages an isolated loopback Vite dev server for `apps/play`, cross-platform
 * headless Chromium/Edge launch, stand-in Auth session seeding, CORS routing,
 * structured pass/fail reporting, and automatic temp-directory cleanup.
 */
import {
  chromium,
  type Browser,
  type BrowserContext,
  type Page,
  type Route,
} from "@playwright/test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { createServer, type ViteDevServer } from "vite";

export const CORS_HEADERS: Record<string, string> = {
  "access-control-allow-origin": "*",
  "access-control-allow-headers": "authorization, content-type, x-spellwake-version",
  "access-control-allow-methods": "GET, POST, OPTIONS",
};

// The browser journeys exercise the local app with stand-in account data.
// Keep optional artwork and catalogue requests local too. Individual suites
// can register more specific responses afterwards via extraRoutes.
async function stubScryfallLookups(context: BrowserContext): Promise<void> {
  const origin = "https://api.scryfall.com";
  await context.route(
    (url) => url.origin === origin && url.pathname === "/cards/random",
    (route) => route.fulfill({ headers: CORS_HEADERS, json: {} }),
  );
  await context.route(
    (url) => url.origin === origin && (url.pathname === "/sets" || url.pathname === "/cards/search"),
    (route) =>
      route.fulfill({
        headers: CORS_HEADERS,
        json: { object: "list", data: [], has_more: false },
      }),
  );
}

export type ApiReply = {
  code: number;
  body: unknown;
};

export type CheckResult = {
  name: string;
  pass: boolean;
  detail?: string;
};

export const makeUuid = (n: number): string =>
  `00000000-0000-4000-8000-${String(n).padStart(12, "0")}`;

export const apiSuccess = (data: unknown): ApiReply => ({
  code: 200,
  body: { status: "success", data },
});

export const apiAccepted = (data: unknown): ApiReply => ({
  code: 202,
  body: { status: "success", data },
});

export const apiFail = (
  data: Record<string, string>,
  code = 409,
): ApiReply => ({
  code,
  body: { status: "fail", data },
});

export const apiError = (message: string, code = 500): ApiReply => ({
  code,
  body: { status: "error", message },
});

export function standInSession(token: string, subject: string) {
  return {
    access_token: token,
    refresh_token: `${token}-refresh`,
    token_type: "bearer",
    expires_in: 86400,
    expires_at: Math.floor(Date.now() / 1000) + 86400,
    user: {
      id: subject,
      aud: "authenticated",
      role: "authenticated",
      app_metadata: {},
      user_metadata: {},
      created_at: "2026-01-01T00:00:00Z",
    },
  };
}

export function assertCondition(
  condition: unknown,
  message: string,
): asserts condition {
  if (!condition) throw new Error(message);
}

/**
 * Buffer a cast reply immediately so slow software-rendered frames cannot
 * outlast the network deadline. Release it after measuring the physical card.
 */
export function holdCastResponse(page: Page, batchUrl: string) {
  return page.evaluateHandle((url) => {
    const original = window.fetch;
    let release!: () => void;
    const held = new Promise<void>((resolve) => {
      release = resolve;
    });
    const gate = {
      buffered: false,
      release,
      restore: () => {
        window.fetch = original;
        release();
      },
    };
    const fetchCast = async (input: RequestInfo | URL, init?: RequestInit) => {
      const response = await original(input, init);
      if (response.url !== url || init?.method !== "POST") return response;
      const body = await response.arrayBuffer();
      gate.buffered = true;
      await held;
      return new Response(body, response);
    };
    Object.assign(window, { fetch: fetchCast });
    return gate;
  }, batchUrl);
}

export async function launchBrowser(swiftShader = false): Promise<Browser> {
  const useSwiftShader = swiftShader ||
    (process.platform === "linux" && process.env["GITHUB_ACTIONS"] === "true");
  const webGlArgs =
    process.platform === "linux" || useSwiftShader
      ? [
          "--enable-webgl",
          "--ignore-gpu-blocklist",
          // Hosted Linux workers have no hardware GPU. Request the software
          // WebGL backend explicitly for these local, intercepted test pages.
          ...(useSwiftShader ? ["--use-angle=swiftshader"] : []),
        ]
      : [];
  const explicitChannel = process.env["PLAYWRIGHT_CHANNEL"];
  if (explicitChannel) {
    return chromium.launch({
      channel: explicitChannel,
      headless: true,
      args: webGlArgs,
    });
  }
  const attempts: Array<{ channel?: string; headless: boolean; args: string[] }> = [
    { channel: "chromium", headless: true, args: webGlArgs },
    { headless: true, args: webGlArgs },
    ...(process.platform === "win32"
      ? [
          { channel: "chrome", headless: true, args: webGlArgs },
          { channel: "msedge", headless: true, args: webGlArgs },
        ]
      : []),
  ];
  let lastError: unknown;
  for (const options of attempts) {
    try {
      return await chromium.launch(options);
    } catch (error) {
      lastError = error;
    }
  }
  throw lastError;
}

export type PlayE2eRuntime = {
  origin: string;
  authOrigin: string;
  apiOrigin: string;
  browser: Browser;
  checks: CheckResult[];
  runCheck: (name: string, fn: () => Promise<void>) => Promise<void>;
  withAuthedPage: (
    options: {
      token: string;
      subject: string;
      viewport?: { width: number; height: number } | undefined;
      answer: (
        method: string,
        url: URL,
        body: unknown,
        bearer: string,
      ) => ApiReply;
      extraRoutes?: ((context: BrowserContext) => Promise<void>) | undefined;
    },
    fn: (harness: {
      page: Page;
      context: BrowserContext;
      sent: (path: string) => Record<string, unknown>[];
    }) => Promise<void>,
  ) => Promise<void>;
  withGuestPage: (
    options: {
      viewport?: { width: number; height: number } | undefined;
      answer: (
        method: string,
        url: URL,
        body: unknown,
        bearer: string,
      ) => ApiReply;
      serveAuth: (route: Route) => Promise<void>;
      seedSession?: { token: string; subject: string } | undefined;
      extraRoutes?: ((context: BrowserContext) => Promise<void>) | undefined;
    },
    fn: (harness: {
      page: Page;
      context: BrowserContext;
      sent: (path: string) => Record<string, unknown>[];
    }) => Promise<void>,
  ) => Promise<void>;
  finish: () => void;
};

export async function withPlayE2eRuntime(
  suiteName: string,
  options: { authPort: number; apiPort: number; swiftShader?: boolean | undefined },
  run: (runtime: PlayE2eRuntime) => Promise<void>,
  base: "/" | "/play/" = "/play/",
  target: "web" | "desktop" = "web",
): Promise<void> {
  const authOrigin = `http://127.0.0.1:${options.authPort}`;
  const apiOrigin = `http://127.0.0.1:${options.apiPort}`;
  const tempDir = await mkdtemp(join(tmpdir(), `spellwake-qualify-${suiteName}-`));
  const appRoot = resolve(dirname(fileURLToPath(import.meta.url)), "..");

  process.env["VITE_SUPABASE_URL"] = authOrigin;
  process.env["VITE_APPLICATION_API_URL"] = apiOrigin;
  process.env["VITE_SUPABASE_PUBLISHABLE_KEY"] = "sb_publishable_local_stand_in";

  const server: ViteDevServer = await createServer({
    root: appRoot,
    mode: target === "desktop" ? "tauri" : base === "/" ? "development" : "subpath",
    define: { "import.meta.env.VITE_DESKTOP_UPDATES": JSON.stringify(target === "desktop" ? "true" : "false") },
    cacheDir: join(tempDir, "vite-cache"),
    server: { port: 0, strictPort: false, host: "127.0.0.1" },
    logLevel: "error",
  });

  let browser: Browser | undefined;
  try {
    await server.listen();
    const address = server.httpServer?.address();
    if (!address || typeof address === "string") {
      throw new Error("Could not resolve Vite server port.");
    }
    const origin = `http://127.0.0.1:${address.port}${base.slice(0, -1)}`;
    browser = await launchBrowser(options.swiftShader);

    const checks: CheckResult[] = [];
    const runCheck = async (
      name: string,
      fn: () => Promise<void>,
    ): Promise<void> => {
      try {
        await fn();
        checks.push({ name, pass: true });
        console.log(`(pass) ${name}`);
      } catch (error) {
        const detail = error instanceof Error ? error.message : String(error);
        checks.push({ name, pass: false, detail });
        console.error(`(fail) ${name}: ${detail}`);
      }
    };

    const withAuthedPage: PlayE2eRuntime["withAuthedPage"] = async (
      options,
      fn,
    ) => {
      const received: { path: string; body: unknown }[] = [];
      const serveApi = async (route: Route): Promise<void> => {
        const req = route.request();
        if (req.method() === "OPTIONS") {
          await route.fulfill({ status: 204, headers: CORS_HEADERS });
          return;
        }
        const url = new URL(req.url());
        const body: unknown = req.postDataJSON();
        if (req.method() === "POST") {
          received.push({ path: url.pathname, body });
        }
        const bearer = (req.headers()["authorization"] ?? "").replace(
          /^Bearer /,
          "",
        );
        const reply = options.answer(req.method(), url, body, bearer);
        await route.fulfill({
          status: reply.code,
          headers: CORS_HEADERS,
          contentType: "application/json",
          body: JSON.stringify(reply.body),
        });
      };

      const serveAuth = async (route: Route): Promise<void> => {
        const req = route.request();
        if (req.method() === "OPTIONS") {
          await route.fulfill({ status: 204, headers: CORS_HEADERS });
          return;
        }
        const url = new URL(req.url());
        if (url.pathname === "/auth/v1/token") {
          await route.fulfill({
            status: 200,
            headers: CORS_HEADERS,
            contentType: "application/json",
            body: JSON.stringify(standInSession(options.token, options.subject)),
          });
          return;
        }
        await route.fulfill({
          status: 404,
          headers: CORS_HEADERS,
          contentType: "application/json",
          body: JSON.stringify({ msg: "No such route." }),
        });
      };

      const context = await browser!.newContext({
        viewport: options.viewport ?? { width: 1440, height: 900 },
        reducedMotion: "reduce",
      });
      try {
        await context.route(`${apiOrigin}/**`, serveApi);
        await context.route(`${authOrigin}/**`, serveAuth);
        await stubScryfallLookups(context);
        await context.route("**/*.glb*", (route) => route.abort());
        if (options.extraRoutes) {
          await options.extraRoutes(context);
        }
        await context.addInitScript(
          ([key, session]) => {
            if (window.sessionStorage.getItem("stand-in-seeded")) return;
            window.sessionStorage.setItem("stand-in-seeded", "1");
            window.localStorage.setItem(key, session);
          },
          [
            `spellwake.auth.v1:${new URL(authOrigin).host}`,
            JSON.stringify(standInSession(options.token, options.subject)),
          ] as const,
        );
        const page = await context.newPage();
        page.on("pageerror", (err) => {
          console.error(`[pageerror] ${err.message}`);
        });
        page.setDefaultTimeout(20_000);
        page.setDefaultNavigationTimeout(45_000);
        await fn({
          page,
          context,
          sent: (p: string) =>
            received
              .filter((r) => r.path === p)
              .map((r) => r.body as Record<string, unknown>),
        });
      } finally {
        await context.close();
      }
    };

    const withGuestPage: PlayE2eRuntime["withGuestPage"] = async (
      options,
      fn,
    ) => {
      const received: { path: string; body: unknown }[] = [];
      const serveApi = async (route: Route): Promise<void> => {
        const req = route.request();
        if (req.method() === "OPTIONS") {
          await route.fulfill({ status: 204, headers: CORS_HEADERS });
          return;
        }
        const url = new URL(req.url());
        const body: unknown = req.postDataJSON();
        if (req.method() === "POST") {
          received.push({ path: url.pathname, body });
        }
        const bearer = (req.headers()["authorization"] ?? "").replace(
          /^Bearer /,
          "",
        );
        const reply = options.answer(req.method(), url, body, bearer);
        await route.fulfill({
          status: reply.code,
          headers: CORS_HEADERS,
          contentType: "application/json",
          body: JSON.stringify(reply.body),
        });
      };

      const context = await browser!.newContext({
        viewport: options.viewport ?? { width: 1440, height: 900 },
        reducedMotion: "reduce",
      });
      try {
        await context.route(`${apiOrigin}/**`, serveApi);
        await context.route(`${authOrigin}/**`, options.serveAuth);
        await stubScryfallLookups(context);
        await context.route("**/*.glb*", (route) => route.abort());
        if (options.extraRoutes) {
          await options.extraRoutes(context);
        }
        if (options.seedSession) {
          await context.addInitScript(
            ([key, session]) => {
              if (window.sessionStorage.getItem("stand-in-seeded")) return;
              window.sessionStorage.setItem("stand-in-seeded", "1");
              window.localStorage.setItem(key, session);
            },
            [
              `spellwake.auth.v1:${new URL(authOrigin).host}`,
              JSON.stringify(
                standInSession(
                  options.seedSession.token,
                  options.seedSession.subject,
                ),
              ),
            ] as const,
          );
        }
        const page = await context.newPage();
        page.on("pageerror", (err) => {
          console.error(`[pageerror] ${err.message}`);
        });
        page.setDefaultTimeout(20_000);
        page.setDefaultNavigationTimeout(45_000);
        await fn({
          page,
          context,
          sent: (p: string) =>
            received
              .filter((r) => r.path === p)
              .map((r) => r.body as Record<string, unknown>),
        });
      } finally {
        await context.close();
      }
    };

    const finish = (): void => {
      const passedCount = checks.filter((c) => c.pass).length;
      const failedCount = checks.length - passedCount;
      console.log(`\n${passedCount} pass\n${failedCount} fail`);
      console.log(
        JSON.stringify(
          {
            suite: suiteName,
            passed: failedCount === 0,
            total: checks.length,
            passedCount,
            failedCount,
            checks,
          },
          null,
          2,
        ),
      );
      if (failedCount > 0) {
        process.exitCode = 1;
      }
    };

    await run({
      origin,
      authOrigin,
      apiOrigin,
      browser,
      checks,
      runCheck,
      withAuthedPage,
      withGuestPage,
      finish,
    });
  } finally {
    await browser?.close();
    await server.close();
    await rm(tempDir, { recursive: true, force: true });
  }
}
