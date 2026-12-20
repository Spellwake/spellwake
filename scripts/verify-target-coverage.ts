// From the repository root, run bun scripts/verify-target-coverage.ts.
// The browser flow is separate. This checks one immutable native state
// through the exact offer parser and draft controls without starting a server.
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const work = mkdtempSync(join(tmpdir(), "target-coverage-"));
const env = {
  ...process.env,
  SPELLWAKE_TARGET_COVERAGE_OUTPUT: join(work, "offer.json"),
};
try {
  for (const cmd of [
    [
      "cargo",
      "test",
      "--locked",
      "--profile",
      "dev-fast",
      "--manifest-path",
      "services/application/Cargo.toml",
      "--lib",
      "six_seat_independent_target_coverage",
    ],
    ["bun", "test", "./apps/play/src/match/target-coverage.test.ts"],
  ]) {
    const result = Bun.spawnSync(cmd, {
      env,
      stdout: "inherit",
      stderr: "inherit",
    });
    if (!result.success) throw Error(`Check failed: ${cmd.join(" ")}`);
  }
} finally {
  rmSync(work, { recursive: true, force: true });
}
