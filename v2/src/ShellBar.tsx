import { english } from "./english";
import { useElementVisible, useVisibleEffect as useEffect } from "./Visibility";
import {useRef,useState} from "react";
import type {ReactNode} from "react";
import {shellView,type ShellView,type TapeItem,type WorldSummary} from "./api";
import {useDisplayDemand,readPrepared} from "./display";
const identity=(item:TapeItem)=>`${item.asset_type}:${item.ticker}`;
const emptyTape: TapeItem[] = [];
const quoteFormat = new Intl.NumberFormat("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
const compactFormat = new Intl.NumberFormat("en-US", { notation: "compact", maximumFractionDigits: 2 });
const tapeNumber = (value: number) => (Math.abs(value) < 100_000 ? quoteFormat : compactFormat).format(value);
export function adoptTape(old:TapeItem[],quotes:TapeItem[],visible:Set<number>):TapeItem[] {
  const ranked=quotes.filter(q=>q.ranked),lookup=new Map(quotes.map(q=>[identity(q),q]));
  if(old.length!==ranked.length)return ranked;
  const held=new Set(old.filter((q,i)=>visible.has(i)&&lookup.has(identity(q))).map(identity));
  const remaining=ranked.filter(q=>!held.has(identity(q)))[Symbol.iterator]();
  return old.map((q,i)=>visible.has(i)&&lookup.has(identity(q))?lookup.get(identity(q))!:remaining.next().value??lookup.get(identity(q))??q);
}
function visibleCells(count:number,cell:number,viewport:number,offset:number) {
  const result:{index:number;left:number;cycle:number}[]=[];const tile=count*cell;
  if(!count||!cell||!viewport)return result;
  for(let origin=-(offset%tile),cycle=0;origin<viewport;origin+=tile,cycle++){
    const first=Math.max(0,Math.floor(-origin/cell));const last=Math.min(count,Math.ceil((viewport-origin)/cell));
    for(let i=first;i<last;i++)result.push({index:i,left:origin+i*cell,cycle});
  }
  return result;
}
function Tape({quotes,onDisplay}:{quotes:TapeItem[];onDisplay:(ids:[string,string][])=>void}) {
  const element=useRef<HTMLDivElement>(null),measure=useRef<HTMLSpanElement>(null);
  const visible = useElementVisible(element);
  const [geometry,setGeometry]=useState({cell:640,width:600});
  const [items,setItems]=useState<TapeItem[]>([]),[offset,setOffset]=useState(0);
  const idsRef=useRef("");
  const cells=visibleCells(items.length,geometry.cell,geometry.width,offset);
  const indices=[...new Set(cells.map(c=>c.index))];const cellSignature=indices.join(":");
  useEffect(()=>{const observer=new ResizeObserver(()=>{if(element.current&&measure.current)setGeometry({cell:measure.current.offsetWidth||640,width:element.current.clientWidth});});if(element.current)observer.observe(element.current);return()=>observer.disconnect();},[]);
  useEffect(()=>{if(visible)setItems(old=>adoptTape(old,quotes,new Set(indices)));},[visible,quotes,cellSignature]);
  useEffect(()=>{if(!visible || !items.length)return;const timer=window.setInterval(()=>setOffset(v=>(v+2)%(items.length*geometry.cell)),66);return()=>window.clearInterval(timer);},[visible,items.length,geometry.cell]);
  useEffect(()=>{const ids=visible?items.map(q=>[q.asset_type,q.ticker] as [string,string]):[];const signature=JSON.stringify(ids);if(signature!==idsRef.current){idsRef.current=signature;onDisplay(ids);}},[visible,items,onDisplay]);
  return <div ref={element} className="ticker-tape" aria-label="Market Ticker · Seven Days"><span ref={measure} className="ticker-measure" aria-hidden="true"/>{cells.map(c=>{
    const item=items[c.index];return <span className="ticker-cell" key={`${c.cycle}:${c.index}`} style={{left:c.left,width:geometry.cell}} data-ticker={item.ticker} data-type={item.asset_type} title={`${item.ticker} · ${quoteFormat.format(item.price)} · 7D ${quoteFormat.format(item.change)}%`}>
      <span>{item.ticker}</span><b>{tapeNumber(item.price)}</b><strong className={item.change>=0?"positive":"negative"}>{item.change>=0?"+":""}{tapeNumber(item.change)}%</strong>
    </span>;
  })}</div>;
}
export function ShellBar({world,busy,allowPause,pausing,onRun,onSave,onLoad,onHour,onDay,onSearch,navigation,onError}:{world:WorldSummary|null;busy:boolean;allowPause:boolean;pausing:boolean;onRun:()=>void;onSave:()=>void;onLoad:()=>void;onHour:()=>void;onDay:()=>void;onSearch:()=>void;navigation:ReactNode;onError:(message:string)=>void}) {
  const [dataResult,setData]=useState<ShellView>();const displayed=useRef<[string,string][]>([]);
  const data=world?readPrepared<ShellView>("shell_view",{worldId:world.world_id,displayed:displayed.current})??dataResult:dataResult;
  const worldRef=useRef(world);worldRef.current=world;
  const update=useDisplayDemand("shell","shell_view",world?{worldId:world.world_id,displayed:displayed.current}:undefined,!!world);
  const updateRef=useRef(update);updateRef.current=update;
  const onDisplay=useRef((ids:[string,string][])=>{displayed.current=ids;if(worldRef.current)updateRef.current({worldId:worldRef.current.world_id,displayed:ids});}).current;
  useEffect(()=>{let active=true;if(!world){setData(undefined);return;}
    shellView(world.world_id,displayed.current).then(v=>{if(active)setData(v);}).catch((e:unknown)=>{if(active)onError(String(e));});
    return()=>{active=false;};
  },[world,onError]);
  return <header className="shell-bar"><div className="brand"><svg className="brand-symbol" viewBox="0 0 28 28" aria-hidden="true"><path fill="currentColor" d="M2 2h6v10l10-10h8L14 14l12 12h-8L8 16v10H2z"/></svg><div>KOCAK <span>MARKETS</span></div></div>
    {navigation}
    <button className="terminal-search" onClick={onSearch} disabled={!world} title="Open Instrument Search · Ctrl+K"><svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="10" cy="10" r="6"/><path d="m15 15 6 6"/></svg><span>Search …</span><kbd>Ctrl K</kbd></button>
    {world&&<div className="shell-cash"><span>Available</span><strong>{english(data?data.cash_gd.toLocaleString("en-US",{minimumFractionDigits:2,maximumFractionDigits:2})+" GD":"…")}</strong></div>}
    <div className="shell-file-actions"><button disabled={!world||busy} onClick={onSave} title="Save World" aria-label="Save"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 3h13l4 4v14H3V3zM7 3v7h10V3M7 21v-7h10v7"/></svg><span className="sr-only">Save</span></button><button disabled={busy} onClick={onLoad} title="Load Save" aria-label="Load"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M3 6h7l2 3h9l-3 12H3zM4 6V3h7l2 3h7v3"/></svg><span className="sr-only">Load</span></button></div>
    <div className="shell-controls"><span className="world-identity">◉ <span>Synthetic World{english(world&&` · ${world.counts.countries} Countries`)}</span></span><time title="Simulation Date">{english((data?.date??world?.date??"").split("-").reverse().join("."))} · {english(String(world?.hour??0).padStart(2,"0"))}:00 UTC</time><span className={`clock-state ${world?.running?"is-running":""}`}><i/>{english(pausing?"Pausing …":world?.running?"Running":"Paused")}</span><button className="advance-day" disabled={!world||busy||world.running} onClick={onDay} title="Advance to Next Day">+1 Day</button><button disabled={!world||busy||world.running} onClick={onHour}>+1 Hour</button><button className="run-control" disabled={!world||(busy&&!allowPause)||pausing} onClick={onRun}>{english(pausing?"Pause …":world?.running?"Ⅱ Pause":"▶ Start")}</button></div>
    {world&&<Tape quotes={data?.tape ?? emptyTape} onDisplay={onDisplay}/>}
  </header>;
}
