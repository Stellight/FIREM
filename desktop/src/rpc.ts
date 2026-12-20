import { invoke } from "@tauri-apps/api/core";

export const call = <T>(action: string, params: object = {}) =>
  invoke<T>("workspace", { action, params });

export function manageMemory(browsing: boolean) {
  let timer: number | undefined;
  let idle: boolean | undefined;
  const target = (low: boolean) => {
    if (low === idle) return;
    idle = low;
    void invoke("memory_target", { idle: low }).catch(() => {});
  };
  const update = () => {
    window.clearTimeout(timer);
    if (browsing) {
      // Keep list filtering in the compact mode. Detail and editing views restore normal priority.
      target(true);
      return;
    }
    target(document.hidden);
    if (!document.hidden) timer = window.setTimeout(() => target(true), 12000);
  };
  const events = browsing
    ? []
    : ["focus", "pointerdown", "keydown", "input", "wheel"];
  events.forEach((event) =>
    window.addEventListener(event, update, { passive: true }),
  );
  document.addEventListener("visibilitychange", update);
  update();
  return () => {
    window.clearTimeout(timer);
    events.forEach((event) => window.removeEventListener(event, update));
    document.removeEventListener("visibilitychange", update);
  };
}
