import { invoke } from "@tauri-apps/api/core";

export interface IpcError {
  code: string;
  message: string;
  detail?: string;
}

export type IpcResult<T> =
  | { ok: true; data: T }
  | { ok: false; error: IpcError };

export async function call<T>(
  command: string,
  args?: Record<string, unknown>,
): Promise<IpcResult<T>> {
  try {
    return { ok: true, data: await invoke<T>(command, args) };
  } catch (raw) {
    const error = raw as Partial<IpcError>;
    return {
      ok: false,
      error: {
        code: error.code ?? "unknown",
        message: error.message ?? String(raw),
        detail: error.detail,
      },
    };
  }
}
