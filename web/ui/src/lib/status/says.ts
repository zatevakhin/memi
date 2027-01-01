import { ago, clockTime, dayAndTime, lasting } from '../time.svelte';
import type { EmbeddingStatus, ServerStatus } from '../types';

/** What the server's status says in words. Everything here is a pure function of the answer and the time. */
export type Tone = 'ok' | 'busy' | 'off' | 'warn' | 'bad';
export type Line = { tone: Tone; text: string; /** What is wrong and since when, or how much is left. */ detail?: string };

const names: Record<string, string> = { store: 'Store', embedding: 'Embeddings', mcp: 'MCP' };
export const partName = (key: string) => names[key] ?? key;

/** Parts of the server that report a problem, with their error. */
export const troubles = (status: ServerStatus) => Object.entries(status.subsystems)
  .flatMap(([key, health]) => (health === 'ok' ? [] : [{ key, error: typeof health === 'string' ? health : health.error?.message ?? health.state }]));

/** The time alone when it is today's. */
export const moment = (at: number, now: number) => {
  const time = new Date(at).toISOString();
  return new Date(at).toDateString() === new Date(now).toDateString() ? clockTime(time) : dayAndTime(time);
};

/** `old` is the time of the last answer, once the server gives none. */
export function serverLine(status: ServerStatus | undefined, now: number, old?: number, error?: string): Line {
  if (old !== undefined || !status) return { tone: 'bad', text: error ?? 'memi does not answer', detail: old ? `Values from ${moment(old, now)}` : undefined };
  const [trouble] = troubles(status).filter(({ key }) => key !== 'embedding');
  if (trouble) return { tone: 'bad', text: `${partName(trouble.key)} reports a problem`, detail: trouble.error };
  return { tone: 'ok', text: `Running for ${lasting(now - Date.parse(status.started_at))}` };
}

/** The engine has one code for no answer and for an answer that is an error; only the message tells them apart. */
const silent = ({ last_error }: EmbeddingStatus) => last_error?.code === 'endpoint_timeout' || last_error?.message === 'could not reach the embedding endpoint';

/** The engine does not say when failures began, only when it last succeeded. */
const lastSuccess = (status: EmbeddingStatus, now: number) => (status.last_success ? `last success ${ago(status.last_success, now).replace(/^now$/, 'just now')}` : 'no success since memi started');

const capital = (text: string) => text.charAt(0).toUpperCase() + text.slice(1);

export function embeddingLine(status: EmbeddingStatus, now: number): Line {
  const { embedded, pending, failed, excluded, eligible, last_error } = status;
  const waiting = pending ? `${pending} waiting` : '';
  if (!status.endpoint) return { tone: 'off', text: 'Embeddings switched off' };
  if (status.consecutive_failures) {
    const since = capital([waiting, lastSuccess(status, now)].filter(Boolean).join(', '));
    return silent(status) ? { tone: 'bad', text: 'Embeddings: no answer', detail: since }
      : { tone: 'bad', text: 'Embeddings: errors', detail: last_error ? `${since}: ${last_error.message}` : since };
  }
  if (failed) return { tone: 'warn', text: `Embeddings: ${failed} failed`, detail: capital([waiting, last_error?.message].filter(Boolean).join(', ')) || undefined };
  if (status.reembedding) return { tone: 'busy', text: 'Embeddings being redone', detail: capital(waiting) };
  if (pending) return { tone: 'busy', text: `Embeddings: ${waiting}` };
  if (!eligible && excluded) return { tone: 'ok', text: 'Nothing to embed', detail: `${excluded} left out by ${excluded === 1 ? 'its type' : 'their type'}` };
  return embedded ? { tone: 'ok', text: 'Embeddings up to date' } : { tone: 'ok', text: 'Nothing to embed yet' };
}

/** For the header: only what the server itself calls a problem. */
export function sign(status: ServerStatus | undefined): string | undefined {
  if (!status) return undefined;
  const found = troubles(status);
  const other = found.find(({ key }) => key !== 'embedding');
  if (other) return `${partName(other.key)}: problem`;
  return found.length ? 'Embeddings down' : undefined;
}

export function bytes(value: number) {
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  let [size, unit] = [value, 0];
  while (size >= 1000 && unit < units.length - 1) { size /= 1000; unit++; }
  return `${unit ? size.toFixed(size < 100 ? 1 : 0) : size} ${units[unit]}`;
}

const wildcard = /^(0\.0\.0\.0|\[::\]):/;
export const everywhere = (address: string) => wildcard.test(address);

export type Setting = { key: string; name: string; value: string; source: string; changed: boolean };
const labels: Record<string, string> = {
  default_scope: 'Default scope', socket: 'Control socket', db: 'Store file', read_only: 'Read-only', max_text_bytes: 'Longest text', semantic_budget_ms: 'Time for search by meaning',
  near_duplicate_threshold: 'Near-duplicates from', recall_counts_as_use: 'Search counts as use', weights: 'Weights in search', allowed_scopes: 'Scopes allowed', events: 'History kept',
  http: 'HTTP', http_host: 'HTTP host', http_port: 'HTTP port', mcp: 'MCP', api: 'CLI API', ui: 'UI', mcp_token: 'MCP token', api_token: 'CLI API token', mcp_output_schema: 'MCP output schemas',
  'embedding.preset': 'Embedding preset', 'embedding.url': 'Embedding endpoint', 'embedding.model': 'Embedding model', 'embedding.dims': 'Embedding dimensions', 'embedding.api_key_env': 'Embedding API key',
  'embedding.batch_size': 'Texts per embedding request', 'embedding.query_template': 'Embedding text of a search', 'embedding.document_template': 'Embedding text of a record', 'embedding.chunk_chars': 'Characters per embedding',
  'embedding.max_attempts': 'Embedding attempts', 'embedding.circuit_failures': 'Failures before a pause', 'embedding.circuit_cooldown_secs': 'Length of the pause',
};
const sources: Record<string, string> = { flag: 'start option', env: 'environment', file: 'configuration file', default: 'default' };
const plain = (key: string) => key.replace(/[._]/g, ' ').replace(/^./, (first) => first.toUpperCase());

function valueOf(key: string, value: unknown): string {
  if (key.endsWith('_token')) return value ? 'set' : 'none';
  if (typeof value === 'boolean') return value ? 'on' : 'off';
  if (value === null || value === undefined) return key === 'allowed_scopes' ? 'all' : 'none';
  if (Array.isArray(value)) return value.join(', ') || 'none';
  if (typeof value === 'object') return Object.entries(value).map(([name, one]) => `${name.replace(/_/g, ' ')} ${one}`).join(', ');
  if (key.endsWith('_bytes')) return `${value} bytes`;
  if (key.endsWith('_ms')) return `${value} ms`;
  if (key.endsWith('_secs')) return `${value} s`;
  return String(value);
}

/** Every setting the server reports, also those nobody here has named. */
export function settingsOf(config: ServerStatus['config']): Setting[] {
  const isOne = (value: unknown): value is { value: unknown; source: string } => typeof value === 'object' && value !== null && 'source' in value;
  const flat = (entries: [string, unknown][], before = ''): Setting[] => entries.flatMap(([name, found]) => {
    const key = before + name;
    if (isOne(found)) return [{ key, name: labels[key] ?? plain(key), value: valueOf(key, found.value), source: sources[found.source] ?? found.source, changed: found.source !== 'default' }];
    return typeof found === 'object' && found !== null ? flat(Object.entries(found), `${key}.`) : [];
  });
  return flat(Object.entries(config)).sort((a, b) => (a.name < b.name ? -1 : 1));
}
