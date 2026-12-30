import { privacy } from './privacy.svelte';

/** The only module that knows how the server is asked. Nothing here writes: the server refuses it. */
export class ApiError extends Error {
  constructor(public code: string, message: string, public details?: Record<string, unknown>) { super(message); }
}

export async function ask<T>(operation: string, body: object = {}, signal?: AbortSignal): Promise<T> {
  const revision = privacy.revision;
  let response: Response;
  try {
    response = await fetch(`/ui/api/${operation}`, {
      method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ ...body, privacy: privacy.level }), signal, cache: 'no-store',
    });
  } catch (error) {
    if (signal?.aborted) throw error;
    throw new ApiError('unreachable', 'memi does not answer');
  }
  const answer = await response.json().catch(() => undefined);
  if (revision !== privacy.revision) throw new ApiError('stale', 'Privacy changed; read again');
  if (!response.ok) throw new ApiError(answer?.error?.code ?? 'error', answer?.error?.message ?? `memi answered ${response.status}`, answer?.error?.details);
  return answer as T;
}

/** Asks with `more` as well. A server from before those fields refuses them and is asked without. */
export const askMore = <T>(operation: string, body: object, more: object): Promise<T> =>
  ask<T>(operation, { ...body, ...more }).catch((error) => { if (error.code !== 'invalid_argument') throw error; return ask<T>(operation, body); });
