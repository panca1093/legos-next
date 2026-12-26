import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { defineConfig } from '@playwright/test';

export default defineConfig({
  testDir: 'journeys',
  testMatch: '*.journey.ts',
  fullyParallel: true,
  workers: 3,
  retries: 0,
  timeout: 45_000,
  expect: { timeout: 10_000 },
  outputDir: join(tmpdir(), `legos-journeys-new-${process.pid}`),
  reporter: 'list',
  use: { channel: 'chrome', viewport: { width: 1440, height: 860 }, trace: 'retain-on-failure', actionTimeout: 10_000 },
});
