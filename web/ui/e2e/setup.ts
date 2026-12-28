import { execFileSync } from 'node:child_process';
import { resolve } from 'node:path';

export default function setup() {
  // Cargo's build script builds the UI. The private target directory keeps this build away from `target/debug/memi`,
  // which a concurrent `cargo test` runs.
  const features = [process.env.MEMI_UI_LUA === '1' ? 'lua' : '', process.env.MEMI_UI_FASTEMBED === '1' ? 'fastembed' : ''].filter(Boolean);
  const output = execFileSync('cargo', [
    'test', '--locked', '--target-dir', `target/${['e2e', ...features].join('-')}`, ...(features.length ? ['--features', features.join(',')] : []),
    '--test', 'ui_browser_fixture', '--no-run', '--message-format=json',
  ], { cwd: resolve(import.meta.dirname, '../../..'), encoding: 'utf8', stdio: ['ignore', 'pipe', 'inherit'], maxBuffer: 32 * 1024 * 1024 });
  const target = output.trim().split('\n').map((line) => JSON.parse(line)).find(
    (event) => event.reason === 'compiler-artifact' && event.target.name === 'ui_browser_fixture' && event.executable,
  );
  if (!target) throw new Error('Cargo did not report a browser fixture executable');
  process.env.MEMI_UI_FIXTURE_BIN = target.executable;
}
