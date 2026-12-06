import { execFileSync } from 'node:child_process';
import { resolve } from 'node:path';

export default function setup() {
  const root = resolve(import.meta.dirname, '../../..');
  const run = (args: string[]) => execFileSync('timeout', args, {
    cwd: root, encoding: 'utf8', stdio: ['ignore', 'pipe', 'inherit'], maxBuffer: 8 * 1024 * 1024,
  });
  run(['60s', 'npm', '--prefix', 'web/ui', 'run', 'build']);
  const output = run(['300s', 'cargo', 'test', '--test', 'ui_browser_fixture', '--no-run', '--message-format=json']);
  const target = output.trim().split('\n').map((line) => JSON.parse(line)).find(
    (event) => event.reason === 'compiler-artifact' && event.target.name === 'ui_browser_fixture' && event.executable,
  );
  if (!target) throw new Error('Cargo did not report a browser fixture executable');
  process.env.MEMI_UI_FIXTURE_BIN = target.executable;
}
