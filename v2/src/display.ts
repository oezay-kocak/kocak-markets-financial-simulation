import { invoke } from "./ipc";
import { englishError } from "./english";
import { useCallback, useEffect, useRef } from "react";
import { useDisplayActive } from "./Visibility";
import type { WorldSummary } from "./api";

type Args = Record<string, unknown>;
export interface ViewRequest { command: string; args: Args }
interface ViewEntry extends ViewRequest { value: unknown; error: string | null }
interface DayFrame { version: number; revision: string; world: WorldSummary; entries: ViewEntry[]; bytes: number }
const signature = (command: string, args: Args) => command + JSON.stringify(args, (_key, value) => value && typeof value === "object" && !Array.isArray(value) ? Object.fromEntries(Object.keys(value).sort().filter(k => value[k] !== undefined).map(k => [k, value[k]])) : value);
const demand = new Map<string, { token: symbol; request: ViewRequest }>();
let generation = 0;
let current: { generation: number; frame: DayFrame; entries: Map<string, ViewEntry> } | undefined;

const chartFlights = new Map<string, Promise<unknown>>();
// Identity only: a restored summary may refresh existing views immediately.
// Weak ownership retains no world data and does not affect later hour frames.
const restoredWorlds = new WeakSet<WorldSummary>();
export function restoredWorld(world: WorldSummary) { restoredWorlds.add(world); return world; }
export function isRestoredWorld(world: WorldSummary) { return restoredWorlds.has(world); }
export function invalidateDisplay() { generation++; current = undefined; chartFlights.clear(); }
let preparationGeneration = 0;
let discardBarrier: Promise<void> = Promise.resolve();
export function discardPreparedHour(resetClock = false): Promise<void> {
  preparationGeneration++;
  discardBarrier = discardBarrier.catch(() => {}).then(() => invoke<void>("discard_next_hour", { resetClock }));
  return discardBarrier;
}
export async function mutateDisplay<T>(run: () => Promise<T>, resetClock = false): Promise<T> {
  await discardPreparedHour(resetClock); invalidateDisplay();
  try { return await run(); } finally { invalidateDisplay(); }
}
export interface HourTicket { ticket: number; baseStep: number; prepareMs: number; computeMs: number; readyAfterMs: number }
export interface ReadyHour { ticket: HourTicket; generation: number; readyAt: number }
const delay = (ms: number) => new Promise<void>(resolve => window.setTimeout(resolve, ms));
function displayRequests(world: WorldSummary) {
  return [...new Map([...demand.values()].filter(v => v.request.args.worldId === world.world_id).map(v => [signature(v.request.command, v.request.args), v.request])).values()];
}
export async function prepareNextHour(world: WorldSummary): Promise<ReadyHour> {
  const token = preparationGeneration; await discardBarrier;
  const started = performance.now();
  while (token === preparationGeneration) {
    try {
      const ticket = await invoke<HourTicket>("prepare_next_hour", { worldId: world.world_id, expectedStep: world.step, requests: displayRequests(world) });
      if (token !== preparationGeneration) throw Error("Next-hour preparation was discarded.");
      return { ticket, generation: token, readyAt: performance.now() + ticket.readyAfterMs };
    } catch (error) {
      const original=error instanceof Error?error.cause??error:error;
      if (token !== preparationGeneration || !String(original).includes("bereits belegt") || performance.now() - started > 15000) throw error;
      await delay(40);
    }
  }
  throw Error("Next-hour preparation was discarded.");
}
function acceptFrame(frame: DayFrame, world: WorldSummary, token: number) {
  if (token !== generation) throw Error("The clock display belongs to a state that has since been replaced.");
  if (frame.version !== 1 || frame.world.world_id !== world.world_id || frame.entries.length > 10 || frame.bytes > 2 * 1024 * 1024 || JSON.stringify(frame.entries).length > 4 * 1024 * 1024) throw Error("Invalid prepared display state.");
  current = { generation, frame, entries: new Map(frame.entries.map(e => [signature(e.command, e.args), e])) };
  return frame.world;
}
export async function publishPreparedHour(world: WorldSummary, hour: ReadyHour): Promise<WorldSummary> {
  await delay(Math.max(0, hour.readyAt - performance.now()) + 2);
  if (hour.generation !== preparationGeneration || hour.ticket.baseStep !== world.step) throw Error("Next-hour preparation was discarded.");
  invalidateDisplay(); const token = generation;
  return acceptFrame(await invoke<DayFrame>("publish_next_hour", { ticket: hour.ticket.ticket }), world, token);
}
export function readPrepared<T>(command: string, args: Args): T | undefined {
  if (!current || current.generation !== generation || current.frame.world.world_id !== args.worldId) return undefined;
  const entry = current.entries.get(signature(command, args));
  return entry && !entry.error ? entry.value as T : undefined;
}
export function hasPrepared(command: string, args: Args) { return !!current && current.generation === generation && current.entries.has(signature(command, args)); }
export function preparedInvoke<T>(command: string, args: Args): Promise<T> {
  const entry = current?.generation === generation && current.frame.world.world_id === args.worldId ? current.entries.get(signature(command, args)) : undefined;
  if (entry) return entry.error ? Promise.reject(new Error(englishError(entry.error),{cause:entry.error})) : Promise.resolve(entry.value as T);
  if (command !== "financial_chart") return invoke<T>(command, args);
  const key = signature(command, args);
  const shared = chartFlights.get(key);
  if (shared) return shared as Promise<T>;
  const request = invoke<T>(command, args);
  // Only concurrent requests in this display generation share a promise.
  // No completed result cache and no growth beyond ten retained flights.
  if (chartFlights.size < 10) {
    chartFlights.set(key, request);
    const release = () => { if (chartFlights.get(key) === request) chartFlights.delete(key); };
    void request.then(release, release);
  }
  return request;
}
export async function advancePrepared(world: WorldSummary, automatic: boolean, unit:"hour"|"day"="hour"): Promise<WorldSummary> {
  await discardPreparedHour(true); invalidateDisplay(); const token = generation;
  const requests = displayRequests(world);
  const hourly=unit==="hour"&&world.hour!==undefined;const args={worldId:world.world_id,expectedDay:world.trading_days,expectedStep:world.step,automatic};
  if (!requests.length) return invoke<WorldSummary>(hourly?"advance_hour":"advance_world", args);
  const frame = await invoke<DayFrame>(hourly?"advance_hour_display":"advance_display", {...args, requests});
  return acceptFrame(frame, world, token);
}
// Only active visible consumers register demand. One packet is retained; old
// packets become unreachable on any command that may alter world/history state.
export function useDisplayDemand(slot: string, command: string, args: Args | undefined, enabled = true) {
  const active = useDisplayActive() && enabled;
  const owner = useRef(Symbol(slot));
  const live = useRef({ active, command }); live.current = { active, command };
  const update = useCallback((next: Args | undefined) => {
    if (live.current.active && next) demand.set(slot, { token: owner.current, request: { command: live.current.command, args: next } });
    else if (demand.get(slot)?.token === owner.current) demand.delete(slot);
  }, [slot]);
  const key = args ? signature(command, args) : "";
  useEffect(() => { update(args); return () => { if (demand.get(slot)?.token === owner.current) demand.delete(slot); }; }, [active, key, update]);
  return update;
}
