import { useEffect, useState } from 'react';

export class ApiFailure extends Error {
  constructor(message: string, readonly code?: string, readonly details?: unknown) { super(message); }
}

export async function read<T>(operation: string, params: object = {}, signal?: AbortSignal): Promise<T> {
  const response = await fetch(`/ui/api/${operation}`, {
    method: 'POST', headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(params), signal,
  });
  if (!response.ok) {
    const body = await response.json().catch(() => undefined);
    throw new ApiFailure(body?.error?.message ?? `HTTP ${response.status}`, body?.error?.code, body?.error?.details);
  }
  return response.json();
}

type Result<T> = { data: T; error?: never } | { error: string; data?: never };

/** Reads `operation` with `params`; `null` params skip the request and leave the result undefined. */
export function useRead<T>(operation: string, params: object | null = {}) {
  const body = JSON.stringify(params);
  const key = `${operation}:${body}`;
  const [result, setResult] = useState<{ key: string; value: Result<T> }>();
  useEffect(() => {
    if (body === 'null') return undefined;
    const controller = new AbortController();
    read<T>(operation, JSON.parse(body), controller.signal).then(
      (data) => { if (!controller.signal.aborted) setResult({ key, value: { data } }); },
      (error: Error) => { if (!controller.signal.aborted) setResult({ key, value: { error: error.message } }); },
    );
    return () => controller.abort();
  }, [body, key, operation]);
  return result?.key === key ? result.value : undefined;
}

export type ApiError = { code: string; message: string };
export type ScopeList = { scopes: { scope: string; live: number; updated_at: string; description?: string | null }[] };
export type ServerStatus = {
  state: string; pid: number; version: string; protocol: number; started_at: string;
  store: { path: string; schema: number; size_bytes: number }; socket: string;
  ui: { enabled: boolean; url: string | null };
  mcp: { enabled: boolean; sessions: number; socket?: string | null; url?: string | null };
  subsystems: Record<string, string | { state: string; error: ApiError }>;
  config: { default_scope: { value: string } };
};
