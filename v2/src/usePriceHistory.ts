import { useState } from "react";
import { financialChart, type FinanceChart, type WorldSummary } from "./api";
import { isRestoredWorld, readPrepared, useDisplayDemand } from "./display";
import { useVisibleEffect } from "./Visibility";

export const DAY_HOURS = 24;
export const WEEK_HOURS = 168;

function moved(chart: FinanceChart) {
  return chart.points.some(point =>
    point.value !== chart.points[0]?.value || (point.ohlc && point.high > point.low));
}

function lastDay(chart: FinanceChart, world: WorldSummary): FinanceChart {
  const cutoff = Date.parse(`${world.date.slice(0, 10)}T${String(world.hour ?? 0).padStart(2, "0")}:00:00Z`) - 86_400_000;
  const recent = (p: { date: string }) => Date.parse(p.date.replace(" ", "T") + "Z") > cutoff;
  const points = chart.points.filter(recent);
  const candles = chart.candles.filter(recent);
  const first = points[0]?.value;
  const last = points.at(-1)?.value;
  const performance = points.length > 1 && first && last !== undefined ? (last / first - 1) * 100 : null;
  return { ...chart, points, candles, performance };
}

export function usePriceHistory(
  world: WorldSummary, kind: string | undefined, ticker: string | undefined,
  range: number, visible: boolean, slot: string,
) {
  const hourly = range === DAY_HOURS || range === WEEK_HOURS;
  const requested = hourly ? WEEK_HOURS : range;
  const key = JSON.stringify([world.world_id, kind, ticker, range]);
  const [result, setResult] = useState<{
    key: string; world: WorldSummary; data?: FinanceChart; range: number; error?: string;
  }>();
  const prior = result?.key === key && (!isRestoredWorld(world) || result.world === world) ? result : undefined;
  const timed = { worldId: world.world_id, kind, ticker, range: requested };
  const week = { ...timed, range: WEEK_HOURS };
  const enabled = visible && !!kind && !!ticker;
  useDisplayDemand(slot, "financial_chart", timed, enabled);
  useDisplayDemand(slot + "-hourly", "financial_chart", week, enabled && !hourly && prior?.range === WEEK_HOURS);

  const select = (base: FinanceChart, fallback?: FinanceChart) => {
    if (range === DAY_HOURS) {
      const day = lastDay(base, world);
      if (moved(day) || day.candles.length) return { data: day, range: DAY_HOURS };
    }
    if (moved(base)) return { data: base, range: requested };
    if (!hourly && fallback && moved(fallback)) return { data: fallback, range: WEEK_HOURS };
    if (base.points.length) return { data: base, range: requested };
    if (fallback?.points.length) return { data: fallback, range: WEEK_HOURS };
    return { data: undefined, range: hourly ? requested : WEEK_HOURS };
  };

  useVisibleEffect(() => {
    if (!visible || !kind || !ticker) return;
    let active = true;
    async function run(assetKind: string, assetTicker: string) {
      try {
        const base = await financialChart(world.world_id, assetKind, assetTicker, requested);
        if (!active) return;
        const fallback = !hourly && !moved(base)
          ? await financialChart(world.world_id, assetKind, assetTicker, WEEK_HOURS)
          : undefined;
        if (active) setResult({ key, world, ...select(base, fallback) });
      } catch (error) {
        if (active) setResult(previous => ({ ...(previous?.key === key && !isRestoredWorld(world) ? previous : { range }), key, world, error: String(error) }));
      }
    }
    void run(kind, ticker);
    return () => { active = false; };
  }, [world, kind, ticker, range, visible]);

  const base = enabled ? readPrepared<FinanceChart>("financial_chart", timed) : undefined;
  const fallback = enabled && !hourly ? readPrepared<FinanceChart>("financial_chart", week) : undefined;
  const prepared = base && (hourly || moved(base) || fallback) ? select(base, fallback) : undefined;
  return { data: prepared ? prepared.data : prior?.data, range: prepared?.range ?? prior?.range ?? range,
    pending: enabled && !prepared && prior?.world !== world && !prior?.data, error: prior?.error };
}
