import { execFileSync } from 'node:child_process';
import { resolve } from 'node:path';

export default function setup() {
  const root = resolve(import.meta.dirname, '../../..');
  const run = (args: string[]) => execFileSync('timeout', args, {
    cwd: root, encoding: 'utf8', stdio: ['ignore', 'pipe', 'inherit'], maxBuffer: 8 * 1024 * 1024,
  });
  // Cargo's build script builds the UI, so no separate `npm run build`.
  // A private target directory: a build here must not replace `target/debug/memi` (CARGO_BIN_EXE_memi)
  // under a concurrent `cargo test` with other features, and vice versa.
  const output = run([
    '600s', 'cargo', 'test', '--target-dir', 'target/e2e', '--test', 'ui_browser_fixture', '--no-run',
    '--message-format=json',
  ]);
  const target = output.trim().split('\n').map((line) => JSON.parse(line)).find(
    (event) => event.reason === 'compiler-artifact' && event.target.name === 'ui_browser_fixture' && event.executable,
  );
  if (!target) throw new Error('Cargo did not report a browser fixture executable');
  process.env.MEMI_UI_FIXTURE_BIN = target.executable;
}
