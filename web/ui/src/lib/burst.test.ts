import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { Burst } from './burst';

beforeEach(() => { vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'performance'] }); });
afterEach(() => { vi.useRealTimers(); });

describe('a burst of changes', () => {
  it('causes one run soon after the first and then at most one per gap', async () => {
    const runs: number[] = [];
    const burst = new Burst(() => { runs.push(performance.now()); }, 300, 2000);
    const start = performance.now();
    // 300 changes within a minute.
    for (let n = 0; n < 300; n++) { burst.poke(); await vi.advanceTimersByTimeAsync(200); }
    const last = performance.now();
    await vi.advanceTimersByTimeAsync(10_000);
    expect(runs[0] - start).toBe(300);
    expect(runs.slice(1).every((at, n) => at - runs[n] >= 2000)).toBe(true);
    expect(runs.at(-1)! - (last - 200)).toBeGreaterThanOrEqual(0);
    expect(runs.at(-1)! - last).toBeLessThan(5000);
  });

  it('never overlaps runs and repeats one that a change overtook', async () => {
    let open = 0; let most = 0; let runs = 0;
    const burst = new Burst(async () => {
      runs++; most = Math.max(most, ++open);
      await new Promise((done) => setTimeout(done, 5000));
      open--;
    }, 100, 1000);
    burst.poke();
    await vi.advanceTimersByTimeAsync(200);
    burst.poke(); burst.poke();
    await vi.advanceTimersByTimeAsync(20_000);
    expect([runs, most]).toEqual([2, 1]);
  });

  it('forgets a waiting run when stopped', async () => {
    const run = vi.fn();
    const burst = new Burst(run, 100, 1000);
    burst.poke(); burst.stop();
    await vi.advanceTimersByTimeAsync(5000);
    expect(run).not.toHaveBeenCalled();
  });
});
