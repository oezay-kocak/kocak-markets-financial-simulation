import { createContext, useContext, useEffect, useLayoutEffect, useRef, useState, useSyncExternalStore, type DependencyList, type EffectCallback, type RefObject } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";

export const DisplayActive = createContext(true);
const subscribe = (notify: () => void) => {
  document.addEventListener("visibilitychange", notify);
  return () => document.removeEventListener("visibilitychange", notify);
};
let minimized = false;
const snapshot = () => document.visibilityState !== "hidden" && !minimized;
// WebView2 does not consistently report native minimization as document.hidden.
// Observe native window events without adding a polling timer or pausing Rust.
export function observeNativeVisibility(onError: (message: string) => void) {
  const internals = (window as Window & { __TAURI_INTERNALS__?: { metadata?: unknown } }).__TAURI_INTERNALS__;
  if (!internals?.metadata) return;
  let disposed = false, sequence = 0;
  const stops: (() => void)[] = [];
  const current = getCurrentWindow();
  const update = async () => {
    const request = ++sequence;
    try {
      const value = await current.isMinimized();
      if (!disposed && request === sequence && minimized !== value) {
        minimized = value; document.dispatchEvent(new Event("visibilitychange"));
      }
    } catch (error) { if (!disposed) onError(String(error)); }
  };
  for (const register of [() => current.onResized(update), () => current.onFocusChanged(update)]) {
    void register().then(stop => { if (disposed) stop(); else stops.push(stop); }).catch(error => { if (!disposed) onError(String(error)); });
  }
  void update();
  return () => { disposed = true; stops.forEach(stop => stop()); minimized = false; };
}
export function usePageVisible() { return useSyncExternalStore(subscribe, snapshot, () => true); }
export function useDisplayActive() { const parent = useContext(DisplayActive); const visible = usePageVisible(); return parent && visible; }

// Cancels publication of outstanding responses through each effect's own cleanup.
// Economic commands and the simulation timer deliberately do not use this hook.
export function useVisibleEffect(effect: EffectCallback, dependencies: DependencyList) {
  const active = useDisplayActive();
  useEffect(() => { if (active) return effect(); }, [active, ...dependencies]);
}
// Start a small visible request before paint; the same active context and
// cleanup still cancel hidden/replaced views. This does not measure visibility
// differently or start work for an inactive pane.
export function useVisibleLayoutEffect(effect: EffectCallback, dependencies: DependencyList) {
  const active = useDisplayActive();
  useLayoutEffect(() => { if (active) return effect(); }, [active, ...dependencies]);
}

export function useElementVisible(element: RefObject<HTMLElement | null>) {
  const active = useDisplayActive();
  const [intersects, setIntersects] = useState(false);
  const observed = useRef<{ host: HTMLElement; observer: IntersectionObserver } | undefined>(undefined);
  useEffect(() => {
    const host = element.current;
    if (host === observed.current?.host && active) return;
    observed.current?.observer.disconnect(); observed.current = undefined;
    if (!host || !active) { setIntersects(false); return; }
    const observer = new IntersectionObserver(entries => setIntersects(entries.some(e => e.isIntersecting && e.intersectionRect.width > 0 && e.intersectionRect.height > 0)));
    observer.observe(host);
    observed.current = { host, observer };
  });
  useEffect(() => () => observed.current?.observer.disconnect(), []);
  return active && intersects;
}
