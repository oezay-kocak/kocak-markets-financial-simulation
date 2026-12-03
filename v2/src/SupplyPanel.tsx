import { english } from "./english";
import { useVisibleEffect as useEffect, useElementVisible } from "./Visibility";
import { useMemo, useRef, useState } from "react";
import * as echarts from "echarts/core";
import { BarChart, GraphChart, ScatterChart, LinesChart } from "echarts/charts";
import { GridComponent, GraphicComponent, GeoComponent, TooltipComponent } from "echarts/components";
import worldGeography from "./worldGeography.json";
import { CanvasRenderer } from "echarts/renderers";
import { supplyRows, supplyDetail, tradeMap, type SupplyRow, type SupplyDetail, type TradeMap, type WorldSummary } from "./api";
import { HistoryChart } from "./HistoryChart";
import { BROKER_CHART_FONT } from "./FinanceChart";
import { useChart } from "./useChart";
import { money } from "./format";
echarts.use([BarChart, GraphChart, ScatterChart, LinesChart, GridComponent, GraphicComponent, GeoComponent, TooltipComponent, CanvasRenderer]);
echarts.registerMap("w01-earth",worldGeography as Parameters<typeof echarts.registerMap>[1]);
const compact = (v:number) => {const abs=Math.abs(v);const [scale,suffix]=abs>=1e9?[1e9,"B"]:abs>=1e6?[1e6,"M"]:abs>=1e3?[1e3,"K"]:[1,""];return (v/Number(scale)).toFixed(2)+suffix;};
const imbalanceColor = (v:number) => v>=.10?"#ff938a":v>=.03?"#d9b276":v<=-.10?"#8de8c1":v<=-.03?"#91baf5":"#9fc6b4";
const pressureColor = (v:number) => v>=.08?"#ff938a":v>=.02?"#d9b276":v<=-.02?"#8de8c1":"#c9d7e6";

const typeLabels:Record<string,string>={Commodity:"Commodities","Processed Product":"Products",Service:"Services",Imbalance:"Imbalances"};
const amount=(v:number)=>v.toLocaleString("en-US",{notation:"compact",maximumFractionDigits:2});
const percent=(v:number)=>`${v>0?"+":""}${money(v)} %`;
function CountryShares({ data }:{data:[string,number][]}) {
  const rows=useMemo(()=>[...data].filter(([,v])=>v>0).sort((a,b)=>b[1]-a[1]).slice(0,12),[data]);
  const option=useMemo<echarts.EChartsCoreOption|undefined>(()=>rows.length?({
    animation:false,
    textStyle:{fontFamily:BROKER_CHART_FONT},
    tooltip:{trigger:"axis",renderMode:"richText",confine:true,valueFormatter:(v:unknown)=>`${money(Number(v),2)} %`},
    grid:{left:8,right:55,top:14,bottom:20,containLabel:true},
    xAxis:{type:"value",axisLabel:{color:"#a1aec0",fontSize:11,formatter:"{value} %",hideOverlap:true},splitLine:{lineStyle:{color:"#293646"}}},
    yAxis:{type:"category",inverse:true,data:rows.map(r=>english(r[0])),axisLabel:{color:"#becadd",fontSize:11,width:110,overflow:"truncate"},axisTick:{show:false},axisLine:{show:false}},
    series:[{name:"Production Share",type:"bar",data:rows.map(r=>r[1]),barMaxWidth:14,itemStyle:{color:"#6597ff",borderRadius:[0,3,3,0]},label:{show:true,position:"right",color:"#d9e4f4",fontSize:11,formatter:(p:{value:number})=>money(p.value,1)+" %"}}]
  }):undefined,[rows]);
  const element=useChart(option);
  return <div className="country-shares" role="img" aria-label="Largest Country Shares of Global Production"><div ref={element} className="chart-canvas"/>{!rows.length&&<p className="empty">No country production data yet.</p>}</div>;
}
export function SupplyPanel({world}:{world:WorldSummary}) {
  const [rows,setRows]=useState<SupplyRow[]>([]);const [kind,setKind]=useState("Commodity");const [search,setSearch]=useState("");const [code,setCode]=useState("");const [detail,setDetail]=useState<SupplyDetail>();const [error,setError]=useState("");const [loading,setLoading]=useState(false);
  const [sort,setSort]=useState<keyof SupplyRow>("code");const [descending,setDescending]=useState(false);
  useEffect(()=>{if(code)return;let active=true;setError("");setLoading(true);supplyRows(world.world_id,kind,search).then(v=>{if(active)setRows(v);}).catch((e:unknown)=>{if(active)setError(String(e));}).finally(()=>{if(active)setLoading(false);});return()=>{active=false;};},[world,kind,search,code]);
  useEffect(()=>{if(!code)return;let active=true;setError("");supplyDetail(world.world_id,code).then(v=>{if(active)setDetail(v);}).catch((e:unknown)=>{if(active)setError(String(e));});return()=>{active=false;};},[world,code]);
  const sorted=useMemo(()=>[...rows].sort((a,b)=>{const av=a[sort],bv=b[sort];const order=typeof av==="number"&&typeof bv==="number"?av-bv:String(av).localeCompare(String(bv),"en");return descending?-order:order;}),[rows,sort,descending]);
  const columns:[keyof SupplyRow,string][]=[["code","Code"],["name","Name"],["type","Type"],["category","Category"],["supply","Produced"],["demand","Demanded"],["inventories","Inventory"],["imbalance","Quantity Balance"],["pressure","Price Pressure"]];
  return <section className="supply-panel supply-workspace" aria-label="Global Supply Chains" data-broker-view="supply">
    <header className="workspace-heading"><h2>Global Supply Chains</h2><span className="market-session"><i/> {world.counts.countries} Countries · {english(world.date)} UTC</span></header>{error&&<p role="alert" className="notice">{english(error)}</p>}
    {!code&&<section className="supply-directory" aria-busy={loading}>
      <header className="supply-toolbar">
        <div className="supply-filters">
          <label>Search<input type="search" aria-label="Search Supply Chains" placeholder="Code, Product or Category" value={search} onChange={e=>setSearch(e.target.value)}/></label>
          <label>Type<select aria-label="Supply Chain Type" value={kind} onChange={e=>setKind(e.target.value)}>{["Commodity","Processed Product","Service","Imbalance"].map(k=><option key={k} value={k}>{english(typeLabels[k])}</option>)}</select></label>
        </div>
        <span className="supply-list-meta" role="status">{loading?"Loading data …":`${rows.length} Matches`}</span>
      </header>
      <div className="table-scroll terminal-data-table supply-table"><table><caption className="sr-only">Commodities, Products and Services</caption>
        <thead><tr>{columns.map(([field,title])=><th key={field} scope="col" aria-sort={sort===field?descending?"descending":"ascending":"none"}><button onClick={()=>{setDescending(sort===field&&!descending);setSort(field);}}>{english(title)}{english(sort===field?descending?" ↓":" ↑":"")}</button></th>)}</tr></thead>
        <tbody>{sorted.map(r=><tr key={r.code} onClick={()=>setCode(r.code)}>
          <th scope="row"><button data-supply={r.code}>{r.code}<span className="row-arrow" aria-hidden="true">↗</span></button></th>
          <td>{english(r.name)}</td><td>{english(typeLabels[r.type]??r.type)}</td><td>{english(r.category)}</td>
          <td title={english(money(r.supply,4))}>{english(amount(r.supply))}</td><td title={english(money(r.demand,4))}>{english(amount(r.demand))}</td><td title={english(money(r.inventories,4))}>{english(amount(r.inventories))}</td>
          <td style={{color:imbalanceColor(r.imbalance)}}>{english(percent(r.imbalance*100))}</td>
          <td style={{color:pressureColor(r.pressure)}}>{english(percent(r.pressure*100))}{r.type==="Commodity"&&r.price>0&&<small>{english(money(r.price))} GD</small>}</td>
        </tr>)}{!loading&&!rows.length&&<tr><td colSpan={9} className="holdings-empty">No matching supply-chain products.</td></tr>}</tbody>
      </table></div>
      <p className="table-hint">Positive balance means excess demand. Negative balance means excess supply. Quantities use the unit of each product.</p>
    </section>}
    {code&&<><button className="supply-back" onClick={()=>{setCode("");setDetail(undefined);}}>← Supply Chain Overview</button>{!detail&&!error&&<p role="status">Loading product data …</p>}{detail&&<section className="supply-detail" aria-label="Supply Chain Details" data-code={detail.row.code}>
      <header className="supply-hero"><div><p className="eyebrow">{english(typeLabels[detail.row.type]??detail.row.type)} · {english(detail.row.category)}</p><h3>{english(detail.row.name)}<span>{detail.row.code}</span></h3></div>{detail.row.type==="Commodity"&&detail.row.price>0&&<div className="supply-price"><span>International Market Price</span><strong>{english(money(detail.row.price))} <small>GD</small></strong></div>}</header>
      <div className="supply-detail-kpis"><article><span>Produced</span><strong>{english(amount(detail.row.supply))}</strong><small className={detail.produced_change<0?"negative":"positive"}>{english(percent(detail.produced_change))} Compared with the Reference</small></article><article><span>Demanded</span><strong>{english(amount(detail.row.demand))}</strong><small className={detail.demanded_change<0?"negative":"positive"}>{english(percent(detail.demanded_change))} Compared with the Reference</small></article><article><span>Inventory</span><strong>{english(amount(detail.row.inventories))}</strong><small>Latest Published Data</small></article><article><span>Quantity Balance</span><strong style={{color:imbalanceColor(detail.row.imbalance)}}>{english(percent(detail.row.imbalance*100))}</strong><small>Demand Minus Supply</small></article><article><span>Price Pressure</span><strong style={{color:pressureColor(detail.row.pressure)}}>{english(percent(detail.row.pressure*100))}</strong><small>Recorded Price Signal</small></article></div>
      <div className={`supply-detail-layout ${detail.hide_countries?"without-countries":""}`}><div className="supply-history"><header className="holdings-heading"><h3>Quantity Trends</h3><span>Observations in Order</span></header><div className="supply-history-grid"><article><header className="panel-title"><h4>Produced</h4></header><HistoryChart name="Produced" color="#6597ff" fontFamily={BROKER_CHART_FONT} points={detail.produced.map((value,i)=>({value,date:String(i+1)}))}/></article><article><header className="panel-title"><h4>Demanded</h4></header><HistoryChart name="Demanded" color="#8de8c1" fontFamily={BROKER_CHART_FONT} points={detail.demanded.map((value,i)=>({value,date:String(i+1)}))}/></article></div></div>
      {!detail.hide_countries&&<aside className="supply-countries"><header className="panel-title"><h3>Top Producing Countries</h3><span>World Share</span></header><CountryShares data={detail.countries}/><details className="all-production-countries"><summary>All Country Shares ({detail.countries.length})</summary><div className="table-scroll terminal-data-table"><table><thead><tr><th>Country</th><th>Share</th></tr></thead><tbody>{detail.countries.map(([name,value])=><tr key={name}><th>{english(name)}</th><td>{english(money(value,2))} %</td></tr>)}</tbody></table></div></details></aside>}
      </div>
    </section>}</>}
  </section>;
}

function TradeChart({data}:{data:TradeMap}) {
  const element=useRef<HTMLDivElement>(null); const chartVisible=useElementVisible(element);
  useEffect(()=>{
    if(!chartVisible||!element.current)return;const chart=echarts.init(element.current);const maxVolume=Math.max(...data.countries.map(c=>c.volume))||1;const maxFlow=Math.max(...data.flows.map(f=>f.value),0)||1;
    const tooltip={trigger:"item" as const,renderMode:"richText" as const,confine:true,backgroundColor:"#182231",borderColor:"#344257",textStyle:{color:"#e8edf5",fontFamily:BROKER_CHART_FONT},formatter:(params:unknown)=>{
      const p=(Array.isArray(params)?params[0]:params) as {name?:string;value?:unknown};
      const values=Array.isArray(p.value)?p.value:[p.value];
      const value=values.map(v=>typeof v==="number"&&Number.isFinite(v)?money(v):typeof v==="string"?english(v):"").filter(Boolean).join(" · ");
      return [english(p.name),value].filter(Boolean).join("\n");
    }};
    const draw=()=>{
      if(data.geography==="earth"){
        const coordinate=(name:string)=>{const c=data.countries.find(c=>c.name===name);return c?[c.position[0]*360-180,90-c.position[1]*180]:[0,0];};
        chart.setOption({
          animation:false,textStyle:{fontFamily:BROKER_CHART_FONT},tooltip,
          geo:{map:"w01-earth",roam:true,left:15,right:15,top:15,bottom:15,label:{show:false},
            itemStyle:{areaColor:"#202f41",borderColor:"#3b4d65"},emphasis:{itemStyle:{areaColor:"#2b4666"}}},
          series:[
            {type:"lines",coordinateSystem:"geo",
              data:data.flows.map(f=>({name:`${english(f.source)} ${f.direction==="total"?"↔":"→"} ${english(f.target)}`,coords:[coordinate(f.source),coordinate(f.target)],value:f.value})),
              lineStyle:{color:"#79a7ff",opacity:.67,width:1.5,curveness:.15},symbol:data.code==="ALL"?["none","none"]:["none","arrow"],symbolSize:6},
            {type:"scatter",coordinateSystem:"geo",data:data.countries.map(c=>({name:english(c.name),value:[...coordinate(c.name),c.volume],symbolSize:5+12*Math.sqrt(Math.max(0,c.volume)/maxVolume),itemStyle:{color:c.balance>=0?"#8de8c1":"#ff938a"}}))}
          ]
        },true);return;
      }
      const width=chart.getWidth(),height=chart.getHeight();const nodes=data.countries.map(c=>({id:c.name,name:english(c.name),x:18+c.position[0]*(width-36),y:18+c.position[1]*(height-36),symbolSize:2*(7+16*Math.sqrt(Math.max(0,c.volume)/maxVolume)),itemStyle:{color:c.balance>=0?"#8de8c1":"#ff938a",opacity:.82,borderColor:"#d7f7ff",borderWidth:1.2},label:{show:true,position:"bottom",color:"#b9d9f4"}}));
      const links=[...data.flows].reverse().map((f,i)=>{const intensity=Math.max(.18,Math.min(1,f.value/maxFlow));return {source:f.source,target:f.target,value:f.value,symbol:["none","arrow"],symbolSize:[0,7+6*intensity],lineStyle:{color:f.direction==="total"?"#22d3ee":"#14b8a6",opacity:.26+.58*intensity,width:1.4+4.2*intensity,curveness:((i%5)-2)*.04},label:{show:true,formatter:compact(f.value),color:"#d7f7ff",backgroundColor:"#080e16",padding:3}};});
      const grid=Array.from({length:11},(_,i)=>({type:"line",shape:{x1:width*(i+1)/12,y1:18,x2:width*(i+1)/12,y2:height-18},style:{stroke:"#233246",opacity:.3},silent:true}));
      const horizontal=Array.from({length:6},(_,i)=>({type:"line",shape:{x1:18,y1:height*(i+1)/7,x2:width-18,y2:height*(i+1)/7},style:{stroke:"#233246",opacity:.3},silent:true}));
      chart.setOption({animation:false,textStyle:{fontFamily:BROKER_CHART_FONT},graphic:[...grid,...horizontal,{type:"ellipse",shape:{cx:width/2,cy:height/2,rx:(width-36)*.45,ry:(height-36)*.45},style:{stroke:"#263a4e",fill:"transparent"},silent:true},{type:"circle",shape:{cx:width/2,cy:height/2,r:42},style:{stroke:"#22d3ee",fill:"#0a121b"},silent:true},{type:"text",style:{x:width/2,y:height/2,text:"Global Market",fontFamily:BROKER_CHART_FONT,fill:"#e5eef8",align:"center",verticalAlign:"middle"},silent:true},...(data.flows.length?[]:[{type:"text",style:{x:width/2,y:height/2+65,text:"No trade flows available yet",fontFamily:BROKER_CHART_FONT,fill:"#8fb6d8",align:"center"},silent:true}])],series:[{type:"graph",layout:"none",left:18,right:18,top:18,bottom:18,roam:false,silent:true,draggable:false,data:nodes,links}]},true);
    };draw();const observer=new ResizeObserver(()=>{chart.resize();draw();});observer.observe(element.current);return()=>{observer.disconnect();chart.dispose();};
  },[data,chartVisible]);
  return <div ref={element} className="trade-chart" role="img" aria-label={`Trade Map: ${data.options.find(([c])=>c===data.code)?.[1]??data.code}`} data-country-count={data.countries.length} data-flow-count={data.flows.length}/>;
}
export function TradePanel({world}:{world:WorldSummary}) {
  const [code,setCode]=useState("ALL");const [data,setData]=useState<TradeMap>();const [error,setError]=useState("");
  useEffect(()=>{let active=true;setError("");tradeMap(world.world_id,code).then(v=>{if(active)setData(v);}).catch((e:unknown)=>{if(active)setError(String(e));});return()=>{active=false;};},[world,code]);
  return <section className="trade-panel trade-workspace" aria-label="Trade Map" data-broker-view="trade">
    <header className="workspace-heading"><h2>Trade Map</h2><span className="market-session"><i/> {english(world.date)} UTC · Synthetic Trade Flows</span></header>{error&&<p role="alert" className="notice">{english(error)}</p>}
    <header className="trade-toolbar"><label>Trade Flow<select aria-label="Trade Flow" value={code} onChange={e=>setCode(e.target.value)}>{(data?.options??[["ALL","All Trade"]]).map(([c,title])=><option key={c} value={c}>{english(c==="ALL"?"All Trade":title)}</option>)}</select></label></header>
    {data&&<>
    <div className="trade-terminal">
      <section className="trade-map-card">
        <TradeChart data={data}/>
        <div className="trade-legend"><span><i className="positive-dot"/> Nonnegative Total Trade Balance</span><span><i className="negative-dot"/> Negative Total Trade Balance</span></div>
        <p className="chart-hint">{data.geography==="earth"&&"Drag to pan · Scroll to zoom · "}{data.code==="ALL"?"Connections show total bilateral trade":"Arrows show trade direction"}</p>
      </section>
      <aside className="trade-routes">
        <header className="panel-title"><h3>Trade Connections</h3><span>{data.flows.length} Flows</span></header>
        <div className="trade-route-labels" aria-hidden="true"><span>Connection</span><span>Model Volume</span></div>
        <div className="trade-route-list" aria-label="Trade connections and model volume">
          {data.flows.map((f,i)=><article key={`${f.source}:${f.target}:${i}`}>
            <p>{english(f.source)} <span>{f.direction==="total"?"↔":"→"}</span> {english(f.target)}</p>
            <strong>{english(money(f.value))}</strong>
          </article>)}
          {!data.flows.length&&<p className="empty">No trade connections for this selection yet.</p>}
        </div>
      </aside>
    </div>
    <details className="trade-country-data"><summary>Country Balances Across All Trade ({data.countries.length})</summary><div className="table-scroll terminal-data-table"><table><thead><tr><th>Country</th><th>Total Trade Volume</th><th>Total Balance</th></tr></thead><tbody>{data.countries.map(c=><tr key={c.name}><th>{english(c.name)}</th><td>{english(money(c.volume))}</td><td className={c.balance<0?"negative":"positive"}>{english(money(c.balance))}</td></tr>)}</tbody></table></div></details></>}
  </section>;
}
