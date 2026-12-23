import { defineConfig } from '@playwright/test';
import { execFileSync } from 'node:child_process';

const executablePath = process.env.MEMI_UI_CHROMIUM || execFileSync('sh', ['-c', 'command -v chromium'], { encoding: 'utf8' }).trim();

export default defineConfig({
  testDir: './e2e',
  globalSetup: './e2e/setup.ts',
  outputDir: './artifacts/playwright',
  reporter: 'line',
  workers: 2,
  timeout: 60_000,
  use: {
    browserName: 'chromium',
    viewport: { width: 1440, height: 900 },
    // Chromium gets only what it needs: with a devShell's whole environment it may not reach the loopback address.
    launchOptions: { executablePath, env: { PATH: process.env.PATH!, HOME: process.env.HOME! } },
  },
});
