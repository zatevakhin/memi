import { useEffect, useState } from 'react';

export async function read<T>(operation: string, params: object = {}, signal?: AbortSignal): Promise<T> {
  const response = await fetch(`/api/${operation}`, {
    method: 'POST', headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(params), signal,
  });
  if (!response.ok) {
    const body = await response.json().catch(() => undefined);
    throw new Error(body?.error?.message ?? `HTTP ${response.status}`);
  }
  return response.json();
}

type Result<T> = { data: T; error?: never } | { error: string; data?: never };

export function useRead<T>(operation: string, params: object = {}) {
  const body = JSON.stringify(params);
  const key = `${operation}:${body}`;
  const [result, setResult] = useState<{ key: string; value: Result<T> }>();
  useEffect(() => {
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
export type ScopeList = { scopes: { scope: string; live: number; updated_at: string }[] };
export type ServerStatus = {
  state: string; pid: number; version: string; protocol: number; started_at: string;
  store: { path: string; schema: number; size_bytes: number }; socket: string;
  ui: { enabled: boolean; url: string | null };
  mcp: { enabled: boolean; sessions: number; socket?: string | null; tcp?: string | null };
  subsystems: Record<string, string | { state: string; error: ApiError }>;
  config: { default_scope: { value: string } };
};
