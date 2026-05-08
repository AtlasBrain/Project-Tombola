import { defineConfig } from "vitest/config";

export default defineConfig({
  test: {
    include: ["sdk/**/*.test.ts", "tests/**/*.test.ts"],
    exclude: ["node_modules", "target", "sdk/src/generated/**", "**/surfpool_smoke.test.ts"],
    testTimeout: 30_000,
    hookTimeout: 30_000,
    pool: "forks",
  },
});
