import { defineConfig } from '@playwright/test';
import { execFileSync } from 'node:child_process';

const executablePath = process.env.MEMI_UI_CHROMIUM || execFileSync(
  'timeout', ['5s', 'sh', '-c', 'command -v chromium'], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'inherit'] },
).trim();

// The Map renders with WebGPU, which headless Chromium does not offer. Run the Map specs headed on a virtual
// display with a Vulkan driver, for example on NixOS with an NVIDIA GPU:
//   nix shell nixpkgs#xvfb-run -c xvfb-run -a -s '-screen 0 1600x1200x24' env MEMI_UI_HEADED=1 \
//     MEMI_UI_VULKAN_ICD=/run/opengl-driver/share/vulkan/icd.d/nvidia_icd.json npm run test:e2e -- map.spec.ts
// Dawn leaves shader-f16 off on NVIDIA Vulkan by default, and Embedding Atlas requires it.
const icd = process.env.MEMI_UI_VULKAN_ICD;
const headed = process.env.MEMI_UI_HEADED === '1';
const webgpu = icd ? [
  '--enable-unsafe-webgpu', '--enable-features=Vulkan', '--use-angle=vulkan', '--ignore-gpu-blocklist',
  '--disable-vulkan-surface', '--disable-gpu-sandbox', '--enable-dawn-features=vulkan_enable_f16_on_nvidia',
  '--hide-scrollbars', // as headless does, so full-page captures are exactly the viewport wide
] : [];

export default defineConfig({
  testDir: './e2e',
  globalSetup: './e2e/setup.ts',
  outputDir: './artifacts/playwright',
  reporter: 'line',
  workers: 1,
  timeout: 90_000,
  use: {
    browserName: 'chromium',
    headless: !headed,
    launchOptions: {
      executablePath,
      args: webgpu,
      env: icd ? {
        ...process.env as Record<string, string>, WAYLAND_DISPLAY: '', VK_ICD_FILENAMES: icd,
        LD_LIBRARY_PATH: `/run/opengl-driver/lib:${process.env.LD_LIBRARY_PATH ?? ''}`,
      } : undefined,
    },
  },
});
