import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import type { Plugin } from "vite";
import hashes from "../runtime-hashes.json" with { type: "json" };

/** Only cache this build's entry scripts and CSS when the browser actually asks for them. */
export function webWorker(): Plugin {
  return {
    name: "spellwake-web-worker",
    apply: "build",
    enforce: "post",
    generateBundle(_, bundle) {
      const files = new Set<string>();
      function include(name: string) {
        const chunk = bundle[name];
        if (!chunk || files.has(name)) return;
        files.add(name);
        if (chunk.type === "chunk") {
          chunk.imports.forEach(include);
          chunk.viteMetadata?.importedCss.forEach(include);
        }
      }
      for (const chunk of Object.values(bundle)) {
        if (chunk.type === "chunk" && chunk.isEntry) include(chunk.fileName);
      }
      const shell = [...files].filter((file) => /^assets\/.+\.(js|css)$/.test(file)).sort();
      const offline = readFileSync(new URL("../src/pwa/offline.html", import.meta.url), "utf8");
      const worker = readFileSync(new URL("../src/pwa/worker.js", import.meta.url), "utf8");
      const version = createHash("sha256")
        .update(worker)
        .update(offline)
        .update(JSON.stringify(shell))
        .update(hashes["logo.svg"])
        .update(hashes["fonts/lora.woff2"])
        .digest("hex")
        .slice(0, 16);
      this.emitFile({
        type: "asset",
        fileName: "sw.js",
        source: [
          `const current = "spellwake-shell-${version}";`,
          `const offline = ${JSON.stringify(offline)};`,
          `const shell = new Set(${JSON.stringify(shell.map((file) => "/" + file))});`,
          worker,
        ].join("\n"),
      });
    },
  };
}
