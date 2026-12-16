declare global {
  interface Window {
    __TAURI__?: {
      core: {
        invoke<T = unknown>(cmd: string, args?: Record<string, unknown>): Promise<T>;
      };
      event: {
        listen<T = unknown>(
          event: string,
          handler: (ev: { payload: T }) => void,
        ): Promise<() => void>;
      };
    };
  }
}

export interface IpcError {
  code: string;
  message: string;
  retryable?: boolean;
}

export function isTauriRuntime(): boolean {
  return Boolean(window.__TAURI__?.core);
}

export async function ipcCall<T = unknown>(
  cmd: string,
  args: Record<string, unknown> = {},
): Promise<T> {
  const core = window.__TAURI__?.core;
  if (!core) {
    throw { code: 'NO_RUNTIME', message: '请在 DevClean 桌面客户端中打开本界面' } as IpcError;
  }
  try {
    return await core.invoke<T>(cmd, args);
  } catch (raw) {
    if (typeof raw === 'string') {
      try {
        throw JSON.parse(raw) as IpcError;
      } catch {
        throw { code: 'IPC_ERROR', message: raw } as IpcError;
      }
    }
    throw (raw as IpcError) ?? { code: 'UNKNOWN', message: '未知错误' };
  }
}

export async function ipcListen<T = unknown>(
  event: string,
  handler: (payload: T) => void,
): Promise<() => void> {
  const ev = window.__TAURI__?.event;
  if (!ev) return () => {};
  return ev.listen<T>(event, (e) => handler(e.payload));
}
