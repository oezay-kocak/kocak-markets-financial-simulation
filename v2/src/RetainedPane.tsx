import { useRef, type ReactNode } from "react";
import type { WorldSummary } from "./api";
import { DisplayActive, useDisplayActive } from "./Visibility";

// Keep V1 page selections while hidden; inactive pages do not subscribe to days.
export function RetainedPane({active,world,children,refresh=true}:{active:boolean;world:WorldSummary;children:(snapshot:WorldSummary)=>ReactNode;refresh?:boolean}) {
  const enabled=useDisplayActive()&&active;
  const last=useRef<ReactNode>(undefined);
  if(last.current===undefined||(enabled&&refresh))last.current=children(world);
  return <DisplayActive.Provider value={enabled}><div hidden={!active}>{last.current}</div></DisplayActive.Provider>;
}
