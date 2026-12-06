import { defineConfig } from '@playwright/test';
import { execFileSync } from 'node:child_process';

const executablePath = process.env.MEMI_UI_CHROMIUM || execFileSync(
  'timeout', ['5s', 'sh', '-c', 'command -v chromium'], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'inherit'] },
).trim();

export default defineConfig({
  testDir: './e2e',
  globalSetup: './e2e/setup.ts',
  outputDir: './artifacts/playwright',
  reporter: 'line',
  workers: 1,
  timeout: 90_000,
  use: {
    browserName: 'chromium',
    headless: true,
    launchOptions: { executablePath },
  },
});
