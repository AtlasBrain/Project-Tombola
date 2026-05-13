import { defineConfig } from "vitest/config";

export default defineConfig({
  test: {
    include: ["sdk/**/*.test.ts", "sdk-v2/**/*.test.ts", "tests/**/*.test.ts"],
    exclude: ["node_modules", "target", "sdk/src/generated/**", "sdk-v2/src/generated/**", "**/surfpool_smoke.test.ts"],
    testTimeout: 30_000,
    hookTimeout: 30_000,
    pool: "forks",
  },
});
