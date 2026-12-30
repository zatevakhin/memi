import { describe, expect, it } from 'vitest';
import type { EmbeddingStatus, ServerStatus } from '../types';
import { bytes, embeddingLine, everywhere, serverLine, settingsOf, sign } from './says';

const now = new Date(2030, 0, 10, 15, 0).getTime();
const before = (minutes: number) => new Date(now - minutes * 60_000).toISOString();
const unreachable = { code: 'endpoint_unavailable', message: 'could not reach the embedding endpoint' };
const embedding = (change: Partial<EmbeddingStatus> = {}): EmbeddingStatus => ({
  provider: 'http', endpoint: 'http://127.0.0.1:1/v1/embeddings', model: 'm', dims: 3, worker: 'idle', embedded: 9, pending: 0, failed: 0, reembedding: false,
  last_success: before(120), last_error: null, consecutive_failures: 0, circuit: 'closed', ...change,
});
const server = (change: Partial<ServerStatus> = {}) => ({ started_at: before(200), subsystems: { store: 'ok', embedding: 'ok', mcp: 'ok' }, embedding: embedding(), ...change }) as ServerStatus;

describe('the server in words', () => {
  it('runs, and for how long', () => {
    expect(serverLine(server(), now)).toEqual({ tone: 'ok', text: 'Running for 3 h 20 min' });
    for (const [minutes, text] of [[-1, 'less than a minute'], [5, '5 min'], [60, '1 h'], [24 * 60, '1 day'], [51 * 60, '2 days 3 h']] as const) {
      expect(serverLine(server({ started_at: before(minutes) }), now).text).toBe(`Running for ${text}`);
    }
  });

  it('does not answer, and since when its values are old', () => {
    const at = now - 60 * 60_000;
    expect(serverLine(server(), now, at)).toMatchObject({ tone: 'bad', text: 'memi does not answer', detail: expect.stringMatching(/^Values from \D*0?2:00|^Values from 14:00/) });
    expect(serverLine(server(), now, at - 86_400_000).detail).toMatch(/9/);
    expect(serverLine(undefined, now)).toEqual({ tone: 'bad', text: 'memi does not answer', detail: undefined });
  });

  it('has a part with a problem', () => {
    const broken = server({ subsystems: { store: { state: 'degraded', error: { code: 'io', message: 'disk full' } }, embedding: 'ok' } });
    expect(serverLine(broken, now)).toEqual({ tone: 'bad', text: 'Store reports a problem', detail: 'disk full' });
    expect(sign(broken)).toBe('Store: problem');
    const down = server({ subsystems: { store: 'ok', embedding: { state: 'degraded', error: unreachable } } });
    // Its own line says it, so the server still runs.
    expect(serverLine(down, now).tone).toBe('ok');
    expect(sign(down)).toBe('Embeddings down');
    expect([sign(server()), sign(undefined)]).toEqual([undefined, undefined]);
  });
});

it('embeddings in words', () => {
  const says = (change: Partial<EmbeddingStatus>) => { const { tone, text, detail } = embeddingLine(embedding(change), now); return [tone, text, detail]; };
  expect(says({})).toEqual(['ok', 'Embeddings up to date', undefined]);
  expect(says({ embedded: 0, last_success: null })).toEqual(['ok', 'Nothing to embed yet', undefined]);
  expect(says({ provider: 'disabled', endpoint: null, embedded: 0 })).toEqual(['off', 'Embeddings switched off', undefined]);
  expect(says({ pending: 5 })).toEqual(['busy', 'Embeddings: 5 waiting', undefined]);
  expect(says({ pending: 120, reembedding: true })).toEqual(['busy', 'Embeddings being redone', '120 waiting']);
  expect(says({ failed: 3, pending: 5, last_error: { code: 'input_too_large', message: 'input is too large' } })).toEqual(['warn', 'Embeddings: 3 failed', '5 waiting, input is too large']);
  expect(says({ failed: 3 })).toEqual(['warn', 'Embeddings: 3 failed', undefined]);
  const failing = { consecutive_failures: 4, last_error: unreachable };
  expect(says(failing)).toEqual(['bad', 'Embeddings: no answer', 'Last success 2 h ago']);
  expect(says({ ...failing, pending: 5, last_success: null })).toEqual(['bad', 'Embeddings: no answer', '5 waiting, no success since memi started']);
  expect(says({ ...failing, last_error: { code: 'endpoint_timeout', message: 'embedding endpoint timed out' } })[1]).toBe('Embeddings: no answer');
  // It answers, but with an error.
  expect(says({ ...failing, last_error: { code: 'endpoint_unavailable', message: 'invalid API key' } })).toEqual(['bad', 'Embeddings: errors', 'Last success 2 h ago: invalid API key']);
});

it('shows local model readiness without an HTTP endpoint', () => {
  const local = embedding({ endpoint: null, provider: 'local', engine: 'llama.cpp' });
  const says = (model_state: EmbeddingStatus['model_state'], extra: Partial<EmbeddingStatus> = {}) => embeddingLine({ ...local, model_state, ...extra }, now);
  expect(says('downloading')).toMatchObject({ tone: 'busy', text: 'Downloading embedding model' });
  expect(says('loading', { pending: 2 })).toMatchObject({ tone: 'busy', text: 'Loading embedding model', detail: 'llama.cpp · 9 embedded · 2 waiting' });
  expect(says('unloaded')).toMatchObject({ tone: 'ok', text: 'Embedding model idle' });
  expect(says('failed', { last_error: { code: 'model_unavailable', message: 'Prepare the model cache' } })).toMatchObject({ tone: 'bad', text: 'Embedding model failed', detail: 'llama.cpp · 9 embedded: Prepare the model cache; last success 2 h ago' });
});

it('puts CPU in the active fallback headline and keeps the reason on Home', () => {
  const fallback = embedding({ provider: 'local', model_state: 'ready', device: 'cpu', backend: 'cpu', fallback_reason: 'Accelerator inference failed' });
  expect(embeddingLine(fallback, now)).toEqual({ tone: 'warn', text: 'Embeddings up to date (CPU fallback)', detail: 'GPU not used: Accelerator inference failed' });
});

it('settings, sizes and addresses', () => {
  const found = settingsOf({
    mcp_token: { value: true, source: 'env' }, allowed_scopes: { value: null, source: 'default' }, events: { value: { max_events: 10, retention_days: 3 }, source: 'default' },
    embedding: { dims: { value: 768, source: 'file' } }, some_day: { value: ['a', 'b'], source: 'flag' },
  });
  expect(found.map(({ name, value, source, changed }) => [name, value, source, changed])).toEqual([
    ['Embedding dimensions', '768', 'configuration file', true], ['History kept', 'max events 10, retention days 3', 'default', false],
    ['MCP token', 'set', 'environment', true], ['Scopes allowed', 'all', 'default', false], ['Some day', 'a, b', 'start option', true],
  ]);
  expect(settingsOf({ embedding: null })).toEqual([]);
  expect([bytes(12), bytes(315_392), bytes(156_155_904), bytes(2_500_000_000)]).toEqual(['12 B', '315 KB', '156 MB', '2.5 GB']);
  expect(['0.0.0.0:3040', '[::]:3040', '127.0.0.1:3040'].map(everywhere)).toEqual([true, true, false]);
});
