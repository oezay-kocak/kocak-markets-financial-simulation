import { useEffect, useLayoutEffect, useRef } from "react";
import * as echarts from "echarts/core";
import { useElementVisible } from "./Visibility";
const referenceDisplayWork = () => (window as Window & { __KM_P45_REFERENCE__?: boolean }).__KM_P45_REFERENCE__ === true;

// One canvas/observer for the mounted chart, including asynchronous empty states.
// Replace options completely so removed indicators/series cannot survive updates.
export function useChart(option: echarts.EChartsCoreOption | undefined, zoomKey?: string, onZoom?: () => void, stableShape?: string) {
  const element = useRef<HTMLDivElement>(null);
  const visible = useElementVisible(element);
  const visibleNow = useRef(visible); visibleNow.current = visible;
  const chart = useRef<ReturnType<typeof echarts.init> | null>(null);
  const lastKey = useRef<string | undefined>(undefined);
  const lastShape = useRef<string | undefined>(undefined);
  const zoom = useRef<{ key: string; ranges: { start?: number; end?: number }[] } | undefined>(undefined);
  const zoomCallback = useRef(onZoom); zoomCallback.current = onZoom;
  useEffect(() => {
    if (!element.current) return;
    const host = element.current;
    const observer = new ResizeObserver(() => { const instance = chart.current; if (visibleNow.current && instance && (instance.getWidth() !== host.clientWidth || instance.getHeight() !== host.clientHeight)) instance.resize(); });
    observer.observe(host);
    return () => { observer.disconnect(); chart.current?.dispose(); chart.current = null; };
  }, []);
  const update = () => {
    if (!element.current || !visible) return;
    const reference = referenceDisplayWork();
    // Only callers with a fixed, complete option shape opt in. Context, schema
    // or series changes and empty states retain a full model replacement.
    const reuse = !reference && !!stableShape && lastShape.current === stableShape && lastKey.current === zoomKey && !!chart.current;
    const captureZoom = () => {
      if (!chart.current || !lastKey.current) return;
      const ranges = chart.current.getOption().dataZoom as { start?: number; end?: number }[] | undefined;
      if (ranges?.length) zoom.current = { key: lastKey.current, ranges: ranges.map(({ start, end }) => ({ start, end })) };
    };
    // getOption clones all chart data. Capture only initial/context zoom and
    // actual zoom interactions; ordinary daily updates reuse the small ranges.
    const contextChanged = lastKey.current !== zoomKey;
    if (reference) captureZoom();
    else if (contextChanged) zoom.current = undefined;
    lastKey.current = zoomKey;
    if (!option) { lastShape.current = undefined; chart.current?.clear(); return; }
    if (!chart.current) {
      chart.current = echarts.init(element.current, undefined, { renderer: "canvas" });
      chart.current.on("datazoom", () => { if (!referenceDisplayWork()) captureZoom(); zoomCallback.current?.(); });
      // Other user interactions can mutate options omitted by the fixed price
      // template. Restore the original full replacement on the next update.
      for (const event of ["legendselectchanged", "brushselected", "restore"]) {
        chart.current.on(event, () => { lastShape.current = undefined; });
      }
      // Optional headless observer; absent during normal operation.
      (window as Window & { __KM_P45_CHART__?: (host: HTMLElement, instance: ReturnType<typeof echarts.init>, init: typeof echarts.init) => void }).__KM_P45_CHART__?.(element.current, chart.current, echarts.init);
    }
    const ranges = zoomKey && zoom.current?.key === zoomKey ? zoom.current.ranges : undefined;
    const effective = ranges && Array.isArray(option.dataZoom) ? { ...option, dataZoom: option.dataZoom.map((value, i) => ({ ...value, ...ranges[i] })) } : option;
    // A normal data update keeps the same canvas size. resize() would perform
    // a complete layout/paint of the old data immediately before setOption().
    // The observer handles actual layout changes; check again when resuming a
    // previously hidden chart whose observer deliberately skipped resizing.
    if (chart.current.getWidth() !== element.current.clientWidth || chart.current.getHeight() !== element.current.clientHeight) chart.current.resize();
    // Axes synthesize pointer defaults from each new dataset. Recreate them
    // too, so growing quantity/ALL series cannot retain a prior endpoint.
    chart.current.setOption(effective, { notMerge: !reuse, ...(reuse ? { replaceMerge: ["series", "xAxis", "yAxis"] } : {}) });
    lastShape.current = stableShape;
    if (!reference && zoomKey && !zoom.current) captureZoom();
  };
  // Update the current data after DOM layout and before paint. The original
  // passive effect can leave a newly committed day showing the prior canvas.
  // Both hooks stay in a fixed order; the opt-in control selects only timing.
  useLayoutEffect(() => { if (!referenceDisplayWork()) update(); }, [option, zoomKey, visible, stableShape]);
  useEffect(() => { if (referenceDisplayWork()) update(); }, [option, zoomKey, visible, stableShape]);
  return element;
}
