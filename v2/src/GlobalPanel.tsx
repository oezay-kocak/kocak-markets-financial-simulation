import { english } from "./english";
import {money} from "./format";
import { useVisibleEffect as useEffect } from "./Visibility";
import { useMemo, useState } from "react";
import { globalOverview, globalDetail, economicCalendar, calendarDetail, type GlobalOverview, type GlobalDetail, type GlobalRow, type CalendarItem, type WorldSummary } from "./api";
import { BROKER_CHART_FONT, FinanceChart } from "./FinanceChart";
import { HistoryChart } from "./HistoryChart";
import { useChart } from "./useChart";
import type { EChartsCoreOption } from "echarts/core";

const names: Record<string,string> = {
 global_m2:"Bank Deposits (Million GD)", central_bank_balance_sheets:"Central Bank Balance Sheets", rrp:"Global RRP", tga:"Global TGA",
 avg_3y_yield:"Government Bonds · 3 Years", avg_5y_yield:"Government Bonds · 5 Years", avg_10y_yield:"Government Bonds · 10 Years",
 yield_curve_3y10y:"Yield Curve · 3 to 10 Years", global_cpi:"Global Inflation", global_gdp_growth:"Global Output Growth (GDP Proxy)",
 global_unemployment:"Global Non-Employment", expected_global_growth:"Growth Expectations", expected_global_cpi:"Inflation Expectations",
 expected_avg_policy_rate:"Expected Policy Rate", macro_surprise_index:"Macro Surprise Index", vix:"Market Stress Index",
 net_liquidity:"Liquidity Composite", regime_risk_score:"Market Risk", regime_inflation_score:"Inflation Pressure", regime_growth_score:"Growth Pressure",
 regime_liquidity_score:"Liquidity Pressure · 90-Day Trend", regime_credit_stress:"Credit Stress"
};
const impacts: Record<string,string> = {
 "Net liquidity component":"Net Liquidity Component", "Drains net liquidity":"Drains Net Liquidity",
 "Short-rate expectations":"Short-Term Interest Rate Expectations", "Curve belly and funding reference":"Curve Belly and Funding Reference",
 "Bond valuation context":"Bond Valuation Context", "Stocks when inverted":"Equities Under an Inverted Yield Curve", "Macro regime reference":"Economic Regime Context",
 "Market growth expectation":"Market Growth Expectations", "Inflation expectation":"Expected Price Developments", "Policy-rate expectation":"Expected Monetary Policy",
 "Report surprise impulse":"Surprises in Published Data", "Stock risk pressure":"Stock Risk Pressure", "Stocks and crypto":"Stocks and Crypto",
 "Risk-on / risk-off regime":"Market Risk Appetite", "Inflation regime pressure":"Inflation Environment", "Growth regime pressure":"Growth Environment",
 "Liquidity regime pressure":"Liquidity Environment", "Credit-stress regime pressure":"Credit Risk"
};
const label = (key:string, fallback:string) => names[key] ?? fallback;
const impact = (text:string) => impacts[text] ?? text;
const direction = (value:number) => value < 0 ? "negative" : value > 0 ? "positive" : "muted";
function YieldCurve({detail,date,onDateChange}:{detail:GlobalDetail;date:string;onDateChange:(date:string)=>void}) {
 const selected=detail.curve_history?.find(p=>p.date===date);
 const option=useMemo<EChartsCoreOption>(()=>({animation:false,textStyle:{fontFamily:BROKER_CHART_FONT},grid:{left:20,right:65,top:selected?40:25,bottom:35},
 legend:{show:!!selected,top:5,textStyle:{color:"#a7bddb"}},
 tooltip:{trigger:"axis",renderMode:"richText",valueFormatter:(v:unknown)=>`${money(Number(v),3)} %`},
 xAxis:{type:"category",data:detail.chart.points.map(p=>p.date),axisLabel:{color:"#8fa4c4"},axisLine:{lineStyle:{color:"#2a3c55"}},axisTick:{show:false}},
 yAxis:{type:"value",position:"right",scale:true,axisLabel:{color:"#8fa4c4",formatter:"{value} %"},splitLine:{lineStyle:{color:"#23334b",type:"dashed"}}},
 series:[{name:"Current",type:"line",data:detail.chart.points.map(p=>p.value),symbolSize:8,lineStyle:{color:"#6597ff",width:2},itemStyle:{color:"#8fb8ff"},areaStyle:{color:"#6597ff",opacity:.06}},
  ...(selected?[{name:`${selected.date}${selected.modelled?" · Modelled":" · Recorded"}`,type:"line" as const,data:selected.yields,symbolSize:7,lineStyle:{color:"#d7af69",type:"dashed" as const},itemStyle:{color:"#d7af69"}}]:[])]
 }),[detail,selected]);
 const element=useChart(option);
 return <>{!!detail.curve_history?.length&&<div className="settings economy-chart-controls">
   <label>Compare with <select aria-label="Historical yield curve date" value={selected?.date??""} onChange={e=>onDateChange(e.target.value)}>
     <option value="">Current curve only</option>
     {detail.curve_history.slice().reverse().map(p=><option key={p.date} value={p.date}>{p.date} · {p.modelled?"Modelled":"Recorded"}</option>)}
   </select></label>
 </div>}
 <div className="history-chart" role="img" aria-label="Government Bond Yields by Maturity"><div ref={element} className="chart-canvas"/></div></>;
}

export function GlobalPanel({ world }: { world: WorldSummary }) {
  const [expanded,setExpanded]=useState(false);
  const [showChartTools, setShowChartTools] = useState(false);
  const [curveDate,setCurveDate]=useState("");
  const [regimeDate,setRegimeDate]=useState("");
  const openIndicator=(value:string)=>{if(value!==key){setKey(value);setDetail(undefined);}setExpanded(true);setShowChartTools(false);};
  const [overview, setOverview] = useState<GlobalOverview>(); const [key, setKey] = useState("net_liquidity");
  const [detail, setDetail] = useState<GlobalDetail>(); const [range, setRange] = useState(132); const [mode, setMode] = useState("Line");
  const [sort, setSort] = useState<keyof GlobalRow>("label"); const [descending, setDescending] = useState(false); const [error, setError] = useState("");
  useEffect(() => {
    let active = true; setError("");
    globalOverview(world.world_id).then(v => { if (active) setOverview(v); }).catch((e: unknown) => { if (active) setError(String(e)); });
    return () => { active = false; };
  }, [world]);
  useEffect(() => {
    if (!key || !expanded) return; let active = true; setError("");
    globalDetail(world.world_id, key, range).then(v => { if (active) setDetail(v); }).catch((e: unknown) => { if (active) setError(String(e)); });
    return () => { active = false; };
  }, [world, key, range, expanded]);
  const rows = [...(overview?.rows ?? [])].sort((a,b)=>{
    const av=sort==="label"?label(a.key,a.label):sort==="impact"?impact(a.impact):a[sort],bv=sort==="label"?label(b.key,b.label):sort==="impact"?impact(b.impact):b[sort];
    const order=typeof av==="number"&&typeof bv==="number"?av-bv:String(av).localeCompare(String(bv),"en");return descending?-order:order;
  });
  const selected=overview?.rows.find(r=>r.key===key),title=label(key,selected?.label??detail?.name??key);
  const canShowCandles = !detail?.fallback && !!detail?.chart.candles.length;
  const chartMode = canShowCandles ? mode : "Line";
  const regimeHistory = detail?.regime_history;
  const selectedRegime = regimeHistory?.find(p => p.date === regimeDate);
  return <section className="global-panel economy-workspace" data-broker-view="global-macro" aria-label="Global Analysis">
    <header className="workspace-heading" hidden={expanded}><div><h2>Global Macro</h2></div><span className="market-session"><i/> {world.counts.countries} Economies · {english(world.date)} UTC</span></header>
    {error && <p role="alert" className="notice">{english(error)}</p>}
    <div hidden={expanded} className="economy-kpis" aria-label="Global Indicators">{overview?.kpis.map(r=><button key={r.key} data-global-kpi={r.key} aria-pressed={key===r.key} onClick={()=>openIndicator(r.key)}><span>{english(label(r.key,r.label))}</span><strong>{english(r.display_value)}</strong><small className={direction(r.daily)}>{english(r.daily_text)} <span>Compared with the Previous Day</span></small></button>)}</div>
    {expanded&&<button className="global-back" onClick={()=>setExpanded(false)}>← Back to Global Macro</button>}
    <div hidden={!expanded} className="economy-analysis"><section className="economy-chart" data-metric={detail?.key} aria-label="Global Indicator Details" aria-busy={!detail&&!error}>
      <header className="economy-metric-heading">
        <h3>{english(title)}</h3>
        <div className="economy-metric-value"><strong>{english(detail?.display_value ?? selected?.display_value ?? "…")}</strong>
          <span className={detail ? direction(detail.daily) : "muted"}>{english(detail ? detail.daily_text : "Loading data …")}</span>
        </div>
      </header>
      {key !== "yield_curve_3y10y" && <div className="settings economy-chart-controls" role="group" aria-label="Configure Indicator Chart">
        {[[22,"1M"],[132,"6M"],[264,"1Y"],[0,"ALL"]].map(([value,text])=>
          <button key={value} aria-pressed={range===value} onClick={()=>setRange(Number(value))}>{english(text)}</button>)}
        <details className="broker-chart-tools" open={showChartTools} onToggle={event=>setShowChartTools(event.currentTarget.open)}>
          <summary>Chart tools</summary><div className="broker-chart-options" role="group" aria-label="Chart style">
            <button aria-pressed={chartMode==="Line"} onClick={()=>setMode("Line")}>Line</button>
            <button disabled={!canShowCandles} aria-pressed={chartMode==="Candle"} onClick={()=>setMode("Candle")}>Candles</button>
          </div>
        </details>
        {!!regimeHistory?.length && <label>Regime on <select aria-label="Historical market regime date"
          value={selectedRegime?.date ?? ""} onChange={event=>setRegimeDate(event.target.value)}>
          <option value="">Current regime only</option>
          {regimeHistory.slice().reverse().map(p=><option key={p.date} value={p.date}>
            {p.date} · {english(p.regime)} · {p.modelled ? "Modelled" : "Recorded"}
          </option>)}
        </select></label>}
      </div>}
      {detail?.curve ? <YieldCurve detail={detail} date={curveDate} onDateChange={setCurveDate}/> : !detail || detail.fallback
        ? <div className="economy-chart-empty" role="status"><p>{detail ? "No history available for this period." : error ? "Indicator data unavailable." : "Loading indicator…"}</p></div>
        : <FinanceChart data={detail.chart} name={english(title)} mode={chartMode} indicators={[]} priceDigits={4} fontFamily={BROKER_CHART_FONT} showNavigator={showChartTools}
          zoomKey={`${world.world_id}:global:${key}:${range}:${chartMode}`}/>}
      <p className="chart-hint">{english(detail?.curve?"Government bond yields at 3, 5 and 10 years":detail?.chart.interval==="Aggregate history"?(key==="global_gdp_growth"?"Includes modelled year-over-year history":"Includes modelled historical observations"):detail&&!detail.fallback&&detail.chart.performance!==null?`Change Over the Selected Period ${money(detail.chart.performance)} %`:"Recorded Simulation Data · No Early Releases")}</p>
    </section><aside className="economy-context"><header className="panel-title"><h3>Market Context</h3><span>GLOBAL</span></header><p className="context-label">Current Market Regime</p><strong className="regime-label">{english(world.market_regime)}</strong><div className="context-divider"/><p className="context-label">Selected Indicator</p><h4>{english(title)}</h4><p className="context-impact">{english(selected?impact(selected.impact):"…")}</p><dl className="balance-facts"><div><dt>Daily Change</dt><dd className={selected?direction(selected.daily):"muted"}>{english(selected?.daily_text??"…")}</dd></div><div><dt>30-Day Change</dt><dd className={selected?direction(selected.monthly):"muted"}>{english(selected?.monthly_text??"…")}</dd></div></dl><p className="muted context-note">A positive change does not indicate an improvement for every indicator.</p></aside></div>
    <section hidden={expanded} className="economy-indicators"><header className="holdings-heading"><h3>Global Indicators</h3><span>{rows.length} Indicators · Select for Chart and Market Context</span></header><div className="table-scroll terminal-data-table"><table><caption className="sr-only">Global Indicators</caption><thead><tr>{([["label","Indicator"],["current","Current"],["daily","Daily Change"],["monthly","30-Day Change"],["impact","Market Impact"]] as [keyof GlobalRow,string][]).map(([field,text])=><th key={field} aria-sort={sort===field?descending?"descending":"ascending":"none"}><button onClick={()=>{setDescending(sort===field&&!descending);setSort(field);}}>{english(text)}{english(sort===field?descending?" ↓":" ↑":"")}</button></th>)}</tr></thead><tbody>{rows.map(r=><tr key={r.key} aria-selected={key===r.key} onClick={()=>openIndicator(r.key)}><th><button data-metric={r.key} onClick={()=>openIndicator(r.key)}>{english(label(r.key,r.label))}</button></th><td>{english(r.display_value)}</td><td className={direction(r.daily)}>{english(r.daily_text)}</td><td className={direction(r.monthly)}>{english(r.monthly_text)}</td><td>{english(impact(r.impact))}</td></tr>)}</tbody></table></div></section>
  </section>;
}

const calendarValue = (v:number|null|undefined,delta=false) => v==null?"—":`${new Intl.NumberFormat("en-US",{maximumFractionDigits:2,minimumFractionDigits:2,signDisplay:"always"}).format(v*100)} ${delta?"pp":"%"}`;
const eventValue = (v:number|null|undefined,r:CalendarItem,delta=false) => r.unit==="%"?calendarValue(v,delta):v==null?"—":`${money(v)} ${r.unit}`;
const expectation = (r:CalendarItem) => r.basis?.startsWith("first observation")?null:r.expected;
export function CalendarPanel({ world, embedded = false }: { world: WorldSummary; embedded?: boolean }) {
  const [offset,setOffset]=useState(0),[filter,setFilter]=useState("");
  const [rows, setRows] = useState<CalendarItem[]>(); const [selection, setSelection] = useState<{ date: string; key: string }>();
  const [detailResult, setDetail] = useState<CalendarItem>(); const [error, setError] = useState("");
  const detail = selection && detailResult?.history_key === selection.key && detailResult.date === selection.date ? detailResult : undefined;
  useEffect(() => {
    let active = true; setError("");
    economicCalendar(world.world_id).then(value => {
      if (!active) return; setRows(value);
      setSelection(old => {
        if (old && value.some(r => r.date === old.date && r.history_key === old.key)) return old;
        const row = value[0];
        return row ? { date: row.date, key: row.history_key } : undefined;
      });
    }).catch((e: unknown) => { if (active) setError(String(e)); });
    return () => { active = false; };
  }, [world]);
  useEffect(() => {
    if (!selection) return;
    let active = true;
    calendarDetail(world.world_id, selection.key).then(value => { if (active) setDetail(value); }).catch((e: unknown) => { if (active) setError(String(e)); });
    return () => { active = false; };
  }, [world, selection]);
  const shown=(rows??[]).filter(r=>`${r.country} ${r.indicator} ${english(r.country)} ${english(r.indicator)} ${r.period}`.toLocaleLowerCase("en").includes(filter.trim().toLocaleLowerCase("en")));
  const pageOffset=Math.min(offset,Math.max(0,Math.floor((shown.length-1)/100)*100));
  const published=rows?.filter(r=>r.actual!==null).length;
  const selectedShown=detail&&shown.some(r=>r.history_key===detail.history_key&&r.date===detail.date);
  return <section className={`calendar-panel calendar-workspace ${embedded?"calendar-embedded":""}`} aria-label="Economic Calendar" data-broker-view={embedded?undefined:"calendar"}>
    {!embedded&&<header className="workspace-heading"><div><p className="eyebrow">KOCAK TERMINAL · RELEASES & EXPECTATIONS</p><h2>Economic Calendar</h2></div><span className="market-session"><i/> {english(world.date)} UTC · Current Simulation State</span></header>}
    {error&&<p role="alert" className="notice">{english(error)}</p>}
    <header className="calendar-toolbar"><div className="calendar-counts"><div><strong>{english(rows?money(rows.length,0):"…")}</strong><span>Releases</span></div><div><strong>{english(published===undefined?"…":money(published,0))}</strong><span>Published</span></div><div><strong>{english(rows&&published!==undefined?money(rows.length-published,0):"…")}</strong><span>Pending</span></div></div><label className="calendar-search"><span>Search Calendar</span><input type="search" value={filter} onChange={e=>{setFilter(e.target.value);setOffset(0);}} placeholder="Country, Company or Indicator"/></label></header>
    <div className="calendar-terminal"><section className="calendar-agenda"><header className="agenda-heading"><h3>Economic Releases</h3><span>{shown.length} Matches · Local Time and UTC as Published</span></header><div className="table-scroll terminal-data-table calendar-table"><table><caption className="sr-only">Economic Releases</caption><thead><tr>{["Release","Country","Indicator / Period","Previous","Forecast","Actual","Surprise"].map(text=><th key={text}>{english(text)}</th>)}</tr></thead><tbody>{shown.slice(pageOffset,pageOffset+100).map(r=><tr key={`${r.date}:${r.history_key}`} aria-selected={selection?.key===r.history_key&&selection.date===r.date} onClick={()=>setSelection({date:r.date,key:r.history_key})}><td className="calendar-when"><strong>{english(r.date)}</strong><span>{english(r.time.split(" · ")[0])}</span><small>{english(r.time.split(" · ").slice(1).join(" · "))}</small></td><td>{english(r.country)}</td><th><button data-calendar={r.history_key} onClick={()=>setSelection({date:r.date,key:r.history_key})}>{english(r.indicator)}</button><small>{english(r.period)}{english(r.basis?` · ${r.basis}`:"")}</small><span className={`release-state ${r.actual!==null?"released":"pending"}`}>{english(r.actual!==null?"Published":"Pending")}</span></th><td>{english(eventValue(r.previous,r))}</td><td className="expected-value">{english(eventValue(expectation(r),r))}</td><td>{english(eventValue(r.actual,r))}</td><td className={r.surprise==null?undefined:direction(r.surprise)}>{english(eventValue(r.surprise,r,true))}</td></tr>)}{rows&&!shown.length&&<tr><td colSpan={7} className="holdings-empty">No matching economic releases.</td></tr>}</tbody></table></div><div className="pagination"><button disabled={pageOffset===0} onClick={()=>setOffset(Math.max(0,pageOffset-100))}>Previous</button><span>{shown.length?pageOffset+1:0}–{Math.min(pageOffset+100,shown.length)} of {shown.length}</span><button disabled={pageOffset+100>=shown.length} onClick={()=>setOffset(pageOffset+100)}>Next</button></div></section>
    <aside className="calendar-inspector" data-release={detail?.history_key} aria-label="Calendar Details" aria-busy={!!selection&&!detail&&!error}>{detail?<><header className="panel-title"><h3>Release Details</h3><span className={`release-state ${detail.actual!==null?"released":"pending"}`}>{english(detail.actual!==null?"Published":"Pending")}</span></header><p className="eyebrow">{english(detail.country)} · {english(detail.period)}</p><h4>{english(detail.indicator)}</h4><div className="release-time"><strong>{english(detail.date)}</strong><span>{english(detail.time)}</span></div><div className="calendar-actual"><span>Actual</span><strong>{english(detail.actual!==null?eventValue(detail.actual,detail):"Pending")}</strong></div><dl className="balance-facts"><div><dt>Previous</dt><dd>{english(eventValue(detail.previous,detail))}</dd></div><div><dt>Forecast</dt><dd className="expected-value">{english(eventValue(expectation(detail),detail))}</dd></div><div><dt>Surprise</dt><dd className={detail.surprise==null?undefined:direction(detail.surprise)}>{english(eventValue(detail.surprise,detail,true))}</dd></div></dl>
      {detail.surprise!=null&&<p className="surprise-caption">{english(detail.surprise>0?"Above Forecast":detail.surprise<0?"Below Forecast":"In Line with Expectations")}{english(detail.unit==="%"?" · Difference in Percentage Points":"")}</p>}
      {detail.basis&&<p className="release-basis">{english(detail.basis)}{detail.price_index!=null&&<> · Published Monthly Average Index {english(money(detail.price_index))}</>}{detail.monthly_change!=null&&<> · Monthly/Initial Change {english(calendarValue(detail.monthly_change))}</>}</p>}
      {!selectedShown&&<p className="release-basis">The selected release is outside the current search filter.</p>}
      <div className="calendar-history"><header className="panel-title"><h3>Report History</h3><span>{detail.history.length} Results</span></header>{detail.history.length>=2?<><HistoryChart name={`${english(detail.indicator)}${english(detail.unit?` (${detail.unit})`:"")}`} points={detail.history.map((value,i)=>({value:detail.unit==="%"?value*100:value,date:String(i+1)}))} fontFamily={BROKER_CHART_FONT}/><p className="chart-hint">Releases in Order</p></>:<p className="empty">The series develops as more reports are published.</p>}</div>
    </>:<div className="calendar-detail-empty"><h3>{selection?"Loading release …":"Select a release"}</h3><p>Published values, forecasts and report history appear here.</p></div>}</aside></div>
  </section>;
}
