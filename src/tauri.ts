import { invoke as rawInvoke } from "@tauri-apps/api/core";
import { listen as rawListen, EventCallback, UnlistenFn } from "@tauri-apps/api/event";

export type { EventCallback, UnlistenFn };

export const isTauri = (): boolean =>
  typeof window !== "undefined" &&
  typeof (window as any).__TAURI_INTERNALS__?.invoke === "function";

export const invoke = async <T,>(cmd: string, args?: Record<string, unknown>): Promise<T> => {
  if (!isTauri()) {
    throw new Error(
      "Ứng dụng đang mở trên trình duyệt Web (Browser Mode), không có môi trường Tauri native. Vui lòng mở ứng dụng Desktop bằng lệnh 'npm run tauri dev' trong terminal!"
    );
  }
  return rawInvoke<T>(cmd, args);
};

export const listen = async <T,>(event: string, handler: EventCallback<T>): Promise<UnlistenFn> => {
  if (!isTauri()) {
    return () => {};
  }
  return rawListen<T>(event, handler);
};
