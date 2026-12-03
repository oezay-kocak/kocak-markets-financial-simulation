import { english } from "./english";
import { useVisibleEffect as useEffect, useVisibleLayoutEffect, useElementVisible } from "./Visibility";
import { memo, useState, useRef, useCallback, useLayoutEffect, type ReactNode, type KeyboardEvent, type PointerEvent } from "react";
import { financialForex, type ForexRequest, type ForexPage, type ForexRow, financialMarkets, financialDetail, financialChart, financialBonds, type AssetDetail, type FinanceChart as ChartData, type InvestorQuote, type MarketPage, type MarketRow, type MarketRequest, type BondRequest, type BondPage, type WorldSummary } from "./api";
import { BROKER_CHART_FONT, FinanceChart, PositioningChart, PreviewChart } from "./FinanceChart";
import { DAY_HOURS, WEEK_HOURS, usePriceHistory } from "./usePriceHistory";
import { useDisplayDemand, readPrepared, hasPrepared, isRestoredWorld } from "./display";

import { fundamentalValue, money } from "./format";
export { money } from "./format";
export const initialMarketRequest: MarketRequest = { kind: "All", search: "", region: "", group: "", sort: "ticker", descending: false, offset: 0 };
type SelectAsset = (quote: InvestorQuote) => void;
export const assetLabel = (kind: string) => (({ Stock: "Stock", Commodity: "Commodity", Crypto: "Crypto", Fund: "Fund / ETF", Index: "Index", Derivative: "Derivative", Forex: "FX", Bond: "Bond" } as Record<string,string>)[kind] ?? kind);
const previewLabel = (label: string) => ({ Price: "Price", Change: "Daily Change", "Market Cap": "Market Cap" } as Record<string,string>)[label] ?? label;
const rangeLabel: Record<number,string> = { 24:"1 Day · Hourly", 168:"7 Days · Hourly", 0: "All", 22: "1 Month", 132: "6 Months", 264: "1 Year" };
export function Pager({ offset, total, loading, onChange }: { offset: number; total: number; loading: boolean; onChange: (offset: number) => void }) {
  return <div className="pagination"><button disabled={loading || offset === 0} onClick={() => onChange(Math.max(0, offset - 100))}>Previous</button><span>{total === 0 ? 0 : offset + 1}–{Math.min(offset + 100, total)} of {total}</span><button disabled={loading || offset + 100 >= total} onClick={() => onChange(offset + 100)}>Next</button></div>;
}
interface MarketDataRowProps {
  row: MarketRow; index: number; day: number; visible: boolean; selected: boolean; tabbable: boolean; loading: boolean;
  labels: Record<string,string>; currencyCodes: Record<string,string>;
  register: (next: HTMLTableRowElement | null, previous: HTMLTableRowElement | null) => void;
  open: (index: number, identity: string) => void;
  keyDown: (event: KeyboardEvent<HTMLTableRowElement>, index: number) => void;
  focus: (index: number) => void;
}
const directoryCap = new Intl.NumberFormat("en-US", { notation: "compact", maximumFractionDigits: 2 });
const MarketDataRow = memo(function MarketDataRow({row:r,index,day,visible,selected,tabbable,loading,labels,currencyCodes,register,open,keyDown,focus}:MarketDataRowProps) {
  const host=useRef<HTMLTableRowElement|null>(null);
  const attach=useCallback((node:HTMLTableRowElement|null)=>{register(node,host.current);host.current=node;},[register]);
  const label=(s:string)=>labels[s]??s;
  return <tr ref={attach} data-row-index={index} data-visible={visible} data-quote-day={day} data-instrument={`${r.asset_type}:${r.ticker}`} tabIndex={tabbable?0:-1} aria-selected={selected} aria-label={`${r.ticker} · ${english(r.name)}`} onClick={()=>open(index,`${r.asset_type}:${r.ticker}`)} onKeyDown={event=>keyDown(event,index)} onFocus={()=>focus(index)}><th scope="row" className="directory-instrument"><button tabIndex={-1} disabled={loading}>{r.ticker}{r.watchlist && <span className="directory-star" aria-label="On watchlist"> ★</span>}</button><span title={english(r.name)}>{english(r.name)}</span></th><td data-field="price" className="numeric">{money(r.price, Math.abs(r.price)<1?6:2)} <small>{r.asset_type === "Index" ? "pts" : english(currencyCodes[r.region]??r.region)}</small></td><td className={`numeric ${r.change < 0 ? "negative" : r.change > 0 ? "positive" : ""}`}>{r.change > 0 ? "+" : ""}{money(r.change)}</td><td className="directory-category"><span>{english(label(r.region))}</span><small>{english(label(r.sector) || assetLabel(r.asset_type))}</small></td><td className="numeric">{directoryCap.format(r.market_cap)} <small>{english(currencyCodes[r.region]??r.region)}</small></td></tr>;
}, (old,next)=>{
  if(old.visible||next.visible)return false;
  // Keep row order, labels and keyboard/selection metadata current. Prices
  // outside the viewport refresh when scrolling/focusing makes them visible.
  return old.index===next.index && old.selected===next.selected && old.tabbable===next.tabbable && old.labels===next.labels && old.currencyCodes===next.currencyCodes && old.register===next.register && old.open===next.open && old.keyDown===next.keyDown && old.focus===next.focus && old.row.ticker===next.row.ticker && old.row.name===next.row.name && old.row.asset_type===next.row.asset_type && old.row.region===next.row.region && old.row.sector===next.row.sector && old.row.watchlist===next.row.watchlist;
});
export const Markets = memo(function Markets({ world, onSelect, onOpen, selected, labels, kind, onKindChange, currencyCodes = {} }: { world: WorldSummary; onSelect: SelectAsset; onOpen?:()=>void; selected?: InvestorQuote; labels: Record<string, string>; kind?:string;onKindChange?:(kind:string)=>void;currencyCodes?:Record<string,string> }) {
  const [request, setRequest] = useState({...initialMarketRequest,kind:kind??initialMarketRequest.kind});
  useEffect(()=>{if(kind!==undefined)setRequest(r=>r.kind===kind?r:{...r,kind,group:"",region:"",search:"",offset:0});},[kind]);
  const [pageResult, setPage] = useState<MarketPage>(); const [loading, setLoading] = useState(false); const [error, setError] = useState("");
  const page = readPrepared<MarketPage>("financial_markets", { worldId: world.world_id, request }) ?? pageResult;
  const viewport=useRef<HTMLDivElement>(null), rowNodes=useRef(new Set<HTMLTableRowElement>()), rowObserver=useRef<IntersectionObserver|undefined>(undefined);
  useLayoutEffect(() => {
    if (viewport.current) viewport.current.scrollTop = 0;
  }, [request.kind, request.offset]);
  const [visibleRows,setVisibleRows]=useState(new Set<number>());
  const live=useRef({page,loading,onSelect,onOpen,selected});live.current={page,loading,onSelect,onOpen,selected};
  const registerRow=useCallback((next:HTMLTableRowElement|null,previous:HTMLTableRowElement|null)=>{
    if(previous){rowNodes.current.delete(previous);rowObserver.current?.unobserve(previous);}
    if(next){rowNodes.current.add(next);rowObserver.current?.observe(next);}
  },[]);
  const focusRow=useCallback((index:number)=>setVisibleRows(old=>old.has(index)?old:new Set([...old,index])),[]);
  const chooseRow=useCallback((index:number,identity:string)=>{
    const current=live.current;if(current.loading||!current.page)return;
    const matches=(row:MarketRow)=>`${row.asset_type}:${row.ticker}`===identity;
    const direct=current.page.rows[index];
    const row=direct&&matches(direct)?direct:current.page.rows.find(matches);
    if(row)current.onSelect(row);
  },[]);
  const openRow=useCallback((index:number,identity:string)=>{
    const current=live.current;
    if(current.loading||!current.page?.rows.some(row=>`${row.asset_type}:${row.ticker}`===identity))return;
    chooseRow(index,identity);current.onOpen?.();
  },[chooseRow]);
  const previewTimer = useRef<number | undefined>(undefined);
  const cancelPreview = () => window.clearTimeout(previewTimer.current);
  useEffect(() => cancelPreview, [request]);
  function previewHoveredRow(event: PointerEvent<HTMLDivElement>) {
    if (event.pointerType !== "mouse") return;
    const row = (event.target as HTMLElement).closest<HTMLTableRowElement>("tr[data-instrument]");
    if (row && event.relatedTarget instanceof Node && row.contains(event.relatedTarget)) return;
    cancelPreview();
    if (!row?.dataset.instrument || row.getAttribute("aria-selected") === "true") return;
    const { rowIndex, instrument } = row.dataset;
    previewTimer.current = window.setTimeout(() => chooseRow(Number(rowIndex), instrument), 170);
  }
  useEffect(()=>{
    if(!viewport.current)return;
    const observer=new IntersectionObserver(entries=>setVisibleRows(old=>{
      const next=new Set(old);let changed=false;
      for(const entry of entries){const index=Number((entry.target as HTMLElement).dataset.rowIndex);const visible=entry.isIntersecting&&entry.intersectionRect.width>0&&entry.intersectionRect.height>0;if(visible!==next.has(index)){changed=true;if(visible)next.add(index);else next.delete(index);}}
      return changed?next:old;
    }),{root:viewport.current,rootMargin:"80px 0px"});
    rowObserver.current=observer;for(const node of rowNodes.current)observer.observe(node);
    return()=>{observer.disconnect();rowObserver.current=undefined;};
  },[world.world_id]);
  useDisplayDemand("markets", "financial_markets", { worldId: world.world_id, request });
  const patch = (p: Partial<MarketRequest>) => setRequest(r => ({ ...r, offset: 0, ...p }));
  const lastMarketWorld = useRef<WorldSummary | undefined>(undefined);
  const completedRequest = useRef<typeof request | undefined>(undefined);
  useVisibleLayoutEffect(() => {
    let active = true;
    const restored = isRestoredWorld(world) && lastMarketWorld.current !== world;
    setLoading(restored || completedRequest.current !== request);
    setError("");
    const run = () => {
      financialMarkets(world.world_id, request).then(p => {
        if (!active) return;
        completedRequest.current = request;
        setPage(p);
        const selected = live.current.selected;
        const row = p.rows.find(r => r.ticker === selected?.ticker && r.asset_type === selected.asset_type);
        if (row) onSelect(row);
        else if (p.rows[0] && (!selected || (!["All","Watchlist"].includes(request.kind) && selected.asset_type!==request.kind))) onSelect(p.rows[0]);
      }).catch((e: unknown) => { if (active) setError(String(e)); }).finally(() => { if (active) setLoading(false); });
    };
    // Restoring a world is not a typing burst, even with retained filters.
    // Consume this exception once; edits on that summary keep their debounce.
    const immediate = (!pageResult && request.search.trim() === "") || restored;
    lastMarketWorld.current = world;
    const timer = immediate || hasPrepared("financial_markets", { worldId: world.world_id, request }) ? (run(), undefined) : window.setTimeout(run, 120);
    return () => { active = false; window.clearTimeout(timer); };
    // Selection does not refetch the complete market page.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [world, request, onSelect]);
  const sort = (column: string) => patch({ sort: column, descending: request.sort === column && !request.descending });
  const label = (s: string) => labels[s] ?? s;
  const rowKey=useCallback((event:KeyboardEvent<HTMLTableRowElement>,index:number)=>{
    if(["Enter"," ","ArrowDown","ArrowUp","Home","End"].includes(event.key)){
      event.preventDefault();const parent=event.currentTarget.parentElement;
      if(live.current.loading||!parent?.children.length)return;
      const next=event.key==="Home"?0:event.key==="End"?parent.children.length-1:Math.max(0,Math.min(parent.children.length-1,index+(event.key==="ArrowDown"?1:event.key==="ArrowUp"?-1:0)));
      const target=parent.children[next] as HTMLElement|undefined;
      if(target?.dataset.instrument){if(event.key==="Enter")openRow(next,target.dataset.instrument);else chooseRow(next,target.dataset.instrument);}
      target?.focus({preventScroll:true});target?.scrollIntoView({block:"nearest",inline:"nearest"});
    }
  },[chooseRow,openRow]);
  return <section aria-label="Markets" className="market-list"><header className="panel-title"><h3>Instruments</h3><span>{english(page?.total.toLocaleString("en-US") ?? "…")} Results</span></header><div className="settings investor-controls market-filters">
    <label>Type<select value={request.kind} onChange={e => {patch({ kind: e.target.value, group: "", region:"", search:"" });onKindChange?.(e.target.value);}}>{[["All", "All"], ["Watchlist", "Watchlist"], ["Stock", "Stocks"], ["Commodity", "Commodities"], ["Crypto", "Crypto"], ["Fund", "Funds & ETFs"], ["Derivative", "Derivatives"], ["Index", "Indices"]].map(([value, name]) => <option key={value} value={value}>{english(name)}</option>)}</select></label>
    <label>Search<input type="search" value={request.search} onChange={e => patch({ search: e.target.value })} placeholder="Symbol, Name, Country or Industry" /></label>
    <label>Region<select value={request.region} onChange={e => patch({ region: e.target.value })}><option value="">All Regions</option>{page?.regions.map(s => <option key={s} value={s}>{english(label(s))}</option>)}</select></label>
    <label>Group<select value={request.group} onChange={e => patch({ group: e.target.value })}><option value="">All Groups</option>{page?.groups.map(s => <option key={s} value={s}>{english(label(s))}</option>)}</select></label>
  </div>{error && <p role="alert">{english(error)}</p>}<p role="status" className="market-load-state">{english(loading ? "Loading market data …" : "Click or press Enter for details · Hover or use arrow keys to preview")}</p>
    <div ref={viewport} className="table-scroll markets-table" onPointerOver={previewHoveredRow} onPointerLeave={cancelPreview}><table><caption>Market Universe</caption><colgroup>{["instrument", "price", "change", "category", "cap"].map(c => <col key={c} className={`col-${c}`} />)}</colgroup><thead><tr>{[["ticker", "Instrument"], ["price", "Last"], ["change", "Day %"], ["region", "Market"], ["market_cap", request.kind === "Fund" ? "AUM" : request.kind === "Derivative" ? "Open Interest" : "Market Cap"]].map(([key, title]) => <th key={key} aria-sort={request.sort === key ? request.descending ? "descending" : "ascending" : "none"}><button onClick={() => sort(key)}>{title}{request.sort === key && <span aria-hidden="true">{request.descending ? " ↓" : " ↑"}</span>}</button></th>)}</tr></thead><tbody>{page?.rows.map((r,index)=><MarketDataRow key={`${r.asset_type}:${r.ticker}`} row={r} index={index} day={(world.step??world.trading_days)} visible={visibleRows.has(index)} selected={selected?.ticker===r.ticker&&selected.asset_type===r.asset_type} tabbable={selected?selected.ticker===r.ticker&&selected.asset_type===r.asset_type:index===0} loading={loading} labels={labels} currencyCodes={currencyCodes} register={registerRow} open={openRow} keyDown={rowKey} focus={focusRow}/>)}</tbody></table></div>
    <Pager offset={request.offset} total={page?.total ?? 0} loading={loading} onChange={offset => patch({ offset })} />
  </section>;
});

export function AssetSheet({ world, kind, ticker, quote, aside, terminal = false, expanded = false, onExpand, currency, backLabel = "Market List", broker }: { world: WorldSummary; kind: string; ticker: string; quote?: InvestorQuote; aside?: ReactNode; terminal?: boolean; expanded?: boolean; onExpand?: () => void; currency?: string; backLabel?: string; broker?: "preview" | "detail" }) {
  const brokerView = broker ?? (terminal && onExpand ? (expanded ? "detail" : "preview") : undefined);
  const brokerDetail = brokerView === "detail";
  const fontFamily = brokerView ? BROKER_CHART_FONT : undefined;
  const identity = `${world.world_id}:${kind}:${ticker}`;
  const [detailResult, setDetail] = useState<{ identity: string; world: WorldSummary; value: AssetDetail }>();
  const [chartResult, setChart] = useState<{ key: string; world: WorldSummary; value: ChartData }>();
  const [range, setRange] = useState(132); const [mode, setMode] = useState("Line"); const [tab, setTab] = useState("chart");
  const [indicators, setIndicators] = useState<number[]>([]); const [metric, setMetric] = useState<string>();
  const [error, setError] = useState(""); const [loading, setLoading] = useState(false);
  const [showPositioning, setShowPositioning] = useState(false);
  const [showResources, setShowResources] = useState(false);
  const [showChartTools, setShowChartTools] = useState(false);
  const mainElement = useRef<HTMLDivElement>(null), chartElement = useRef<HTMLDivElement>(null), previewElement = useRef<HTMLElement>(null);
  const mainVisible=useElementVisible(mainElement), chartVisible=useElementVisible(chartElement), previewVisible=useElementVisible(previewElement);
  const needDetail=mainVisible || (terminal && previewVisible);
  const quantityRange = range === DAY_HOURS || range === WEEK_HOURS ? 132 : range;
  const detailArgs = { worldId: world.world_id, kind, ticker };
  const chartArgs = { ...detailArgs, range: quantityRange, quantity: metric };
  const chartKey = `${identity}:${quantityRange}:${metric ?? "price"}`;
  const prices = usePriceHistory(world, kind, ticker, range,
    (!metric && tab === "chart" && chartVisible) || (terminal && previewVisible && !expanded), "asset-prices");
  const priceRange = prices.range;
  useDisplayDemand("asset-detail", "financial_detail", detailArgs, needDetail && kind !== "Forex");
  useDisplayDemand("asset-chart", "financial_chart", chartArgs, !!metric && tab === "chart" && chartVisible);
  const restored = isRestoredWorld(world);
  const detail = readPrepared<AssetDetail>("financial_detail", detailArgs) ?? (detailResult?.identity === identity && (!restored || detailResult.world === world) ? detailResult.value : undefined);
  const quantity = readPrepared<ChartData>("financial_chart", chartArgs) ?? (chartResult?.key === chartKey && (!restored || chartResult.world === world) ? chartResult.value : undefined);
  const chart = metric ? quantity : prices.data;
  const shownRange = metric ? quantityRange : priceRange;
  const candleAvailable = !!chart?.candles.length;
  const shownMode = !metric && candleAvailable ? mode : "Line";
  const supportsIndicators = ["Stock", "Commodity", "Crypto", "Fund", "Index"].includes(kind);
  useEffect(() => { setTab("chart"); setMetric(undefined); setDetail(undefined); }, [kind, ticker]);
  useEffect(() => {
    if (kind === "Forex" || !needDetail) return;
    let active = true; setError("");
    financialDetail(world.world_id, kind, ticker).then(d => { if (active) setDetail({ identity, world, value: d }); }).catch((e: unknown) => { if (active) setError(String(e)); });
    return () => { active = false; };
  }, [world, kind, ticker, needDetail]);
  useEffect(() => {
    if (!metric || tab !== "chart" || !chartVisible) return;
    let active = true;
    setLoading(true);
    financialChart(world.world_id, kind, ticker, quantityRange, metric)
      .then(value => { if (active) setChart({ key: chartKey, world, value }); })
      .catch((e: unknown) => { if (active) setError(String(e)); })
      .finally(() => { if (active) setLoading(false); });
    return () => { active = false; };
  }, [world, kind, ticker, quantityRange, metric, chartKey, tab, chartVisible]);
  const currencyLabel=currency??detail?.region??quote?.region??"";
  const keyMetrics=detail?.metrics.filter(m=>["Rating","Dividend Yield","FCF Margin","Revenue"].includes(m.label)).slice(0,4)??[];
  const metricName=(label:string)=>({"Dividend Yield":"Dividend","FCF Margin":"FCF Margin","Revenue":"Revenue","Market Cap":"Market Cap","Change":"Daily Change","Price":"Price"} as Record<string,string>)[label]??label;
  const compact=(value:number)=>new Intl.NumberFormat("en-US",{notation:Math.abs(value)>=1_000_000?"compact":"standard",maximumFractionDigits:2}).format(value);
  const chosen = detail?.supply.find(r => `${r.role}:${r.code}` === metric);
  const change = detail?.change ?? quote?.change;
  const chartStyles = !metric && <div className="chart-style-switch" role="group" aria-label="Price chart style">
    <button aria-pressed={mode === "Line"} onClick={() => setMode("Line")}>Line</button>
    <button aria-pressed={mode === "Candle"} onClick={() => {
      setMode("Candle");
      if (!candleAvailable && range !== DAY_HOURS && range !== WEEK_HOURS) setRange(WEEK_HOURS);
    }}>Candles</button>
  </div>;
  const chartTools = !chosen && supportsIndicators && shownRange !== WEEK_HOURS && shownRange !== DAY_HOURS &&
    [20, 50, 200].map(period =>
      <button key={period} aria-pressed={indicators.includes(period)} onClick={() =>
        setIndicators(active => active.includes(period) ? active.filter(value => value !== period) : [...active, period])}>EMA {period}</button>);
  const chartFacts = tab === "chart" && keyMetrics.length > 0 && <dl className="instrument-fundamentals">{keyMetrics.map(m =>
    <div key={m.label}><dt>{english(metricName(m.label))}</dt>
      <dd>{english(typeof m.value === "number" ? compact(m.value) : m.value)}{english(m.unit === "money" ? ` ${currencyLabel}` : m.unit)}</dd>
    </div>)}</dl>;
  return <section className={`asset-sheet ${terminal ? "terminal-sheet" : ""}`} aria-label="Instrument Details" data-broker-sheet={brokerView} data-instrument={`${kind}:${ticker}`}>
    <div ref={mainElement} className="instrument-main"><header className="instrument-heading"><div><p className="eyebrow">{english(assetLabel(kind))} · {english(detail?.region ?? quote?.region)}</p><h3>{detail?.name ?? quote?.name ?? ticker} {kind !== "Forex" && <span>{ticker}</span>}</h3></div><div className="instrument-price"><strong>{english(detail || quote ? money(detail?.price ?? quote!.price,kind==="Forex"?6:Math.abs(detail?.price??quote!.price)<1?6:2) : "…")} <small>{english(currencyLabel)}</small></strong><span className={change !== undefined && change < 0 ? "negative" : "positive"}>{english(change !== undefined ? `${change > 0 ? "+" : ""}${money(change)} %` : "Loading details …")}</span>{detail?.market_status&&<span className="market-status-inline" data-market-open={detail.market_status.open} tabIndex={0} aria-label={`${english(detail.market_status.open?"Market Open":"Market Closed")} · ${english(detail.market_status.local_time)} · ${english(detail.market_status.zone)}${english(detail.market_status.next_open?` · Opens ${detail.market_status.next_open} UTC`:"")}`} title={`${english(detail.market_status.local_time)} (${english(detail.market_status.zone)}, Fixed Standard Time)${english(detail.market_status.next_open?` · Opens ${detail.market_status.next_open.replace("T"," ")} UTC`:"")}${english(detail.market_status.last_price_at?` · Last Price ${detail.market_status.last_price_at.replace("T"," ")} UTC`:"")}${english(detail.market_status.nav!=null?` · NAV ${money(detail.market_status.nav)}`:"")}`}>● {english(detail.market_status.open?"Market Open":"Market Closed")}</span>}</div>{onExpand && <button className="expand-chart" aria-pressed={expanded} onClick={onExpand} title={expanded ? `Back to ${backLabel}` : "Open Full Details"}>{expanded ? `← Back to ${backLabel}` : "Open Details ↗"}</button>}</header>
    {(error || prices.error) && <p role="alert" className="notice">{english(error || prices.error)}</p>}
    {kind==="Stock"&&detail?.corporate_action&&<p className="notice corporate-action" data-merger-status={detail.corporate_action.status}><strong>{english(detail.corporate_action.status==="completed"?"Merger Completed":detail.corporate_action.status==="cancelled"?"Acquisition Cancelled":"Cash Acquisition Announced")}</strong> · {english(detail.corporate_action.buyer_name)} → {english(detail.corporate_action.target_name)} · {english(money(detail.corporate_action.price,4))} {english(detail.region)} Per Share · Period End {english(detail.corporate_action.closes.replace("T"," "))} UTC</p>}
    {kind==="Stock"&&detail?.financial_distress&&detail.financial_distress.label!=="Normalbetrieb"&&<p className="report-status" aria-label="Financial Status">{english(detail.financial_distress.label)} · Since {english(detail.financial_distress.since)}</p>}
    {kind==="Stock"&&detail?.report_status&&<p className="report-status">{english(detail.quarterly_report?` ${detail.quarterly_report.final_report?"Latest Partial Report":"Quarterly Report"} ${detail.quarterly_report.period} · Published ${detail.quarterly_report.at.replace("T"," ")} UTC`:detail.report_status)}</p>}
    {kind==="Stock"&&!!detail?.quarterly_report?.acquisition_cash_flow&&<p className="report-status">Net Acquisition Cash Flow · Quarter: {english(money(detail.quarterly_report.acquisition_cash_flow))} {english(detail.region)}</p>}
    {(!brokerDetail || !["Forex","Bond"].includes(kind) || !!detail?.metrics.length) && <div className="finance-tabs" role="tablist" aria-label="Instrument View">{[["chart", "Chart"], ...(detail?.metrics.length ? [["overview", kind === "Fund" ? "Overview" : "Fundamentals"]] : []), ...(["Stock", "Crypto", "Fund"].includes(kind) ? [["supply", kind === "Fund" ? "Allocations" : "Supply Chain"]] : [])].map(([id, name]) => <button key={id} role="tab" aria-selected={tab === id} onClick={() => setTab(id)}>{english(name)}</button>)}</div>}
    <div className="instrument-detail-body">
    {brokerDetail && chartFacts}
    {tab === "chart" && <div ref={chartElement} className="instrument-chart-region"><div className="settings investor-controls">{[[24, "1D"], [168,"7D · 1H"],[22, "1M"], [132, "6M"], [264, "1Y"], [0, "ALL"]].map(([value, name]) => <button key={value} aria-pressed={(chart ? shownRange : range) === value} disabled={!!metric && (value === DAY_HOURS || value === WEEK_HOURS)} onClick={() => setRange(Number(value))}>{english(name)}</button>)}
      {chartStyles}
      {brokerDetail && !chosen ? <details className="broker-chart-tools" open={showChartTools} onToggle={event => setShowChartTools(event.currentTarget.open)}>
        <summary>Chart tools</summary><div className="broker-chart-options" role="group" aria-label="Chart style and indicators">{chartTools}</div>
      </details> : chartTools}
      {chosen && <button onClick={() => setMetric(undefined)}>Open Price History</button>}
      <span role="status">{english(loading && !chart ? "Loading history …" : chart?.performance !== null && chart ? `Change ${money(chart.performance)} %` : "")}{english(mode === "Candle" && !chosen && chart ? ` · ${chart.interval}` : "")}</span>
    </div><FinanceChart priceDigits={kind === "Forex" ? 6 : undefined} name={english(chosen ? `${chosen.name} · Company Quantity` : kind === "Bond" ? "Bond Price" : "Price")} data={chart} mode={shownMode} indicators={!chosen && supportsIndicators && shownRange!==WEEK_HOURS && shownRange!==DAY_HOURS ? indicators : []} zoomKey={`${kind}:${ticker}:${shownRange}:${metric ?? "price"}:${shownMode}`} fontFamily={fontFamily} showNavigator={!brokerDetail || (showChartTools && !chosen)} pending={!metric && prices.pending} emptyLabel={metric ? undefined : "No recorded price movement yet."} />
      {!metric && mode === "Candle" && !candleAvailable && !prices.pending
        ? <p className="chart-hint">Candles appear when live open, high, low and close prices are available.</p>
        : chart && <p className="chart-hint">Scroll to zoom · {(!brokerDetail || (showChartTools && !chosen)) && "Drag the range below · "}{english(shownRange===DAY_HOURS?"Hourly Data · Last Day · UTC":shownRange===WEEK_HOURS?"Hourly Data · Last Seven Days · UTC":chart.interval==="Aggregate history"?(shownMode==="Candle"?"Live Candles":"Includes Aggregate Historical Closes"):"Daily Simulation Data")}</p>}
      {detail && ["Stock", "Commodity", "Crypto"].includes(kind) && (detail.long_interest > 0 || detail.short_interest > 0) && <details className="positioning" onToggle={event => setShowPositioning(event.currentTarget.open)}><summary>Long / Short Interest {english(detail.squeeze_pressure > 0 ? "· Short Squeeze" : detail.squeeze_pressure < 0 ? "· Long Squeeze" : "")}</summary>{showPositioning && <PositioningChart long={detail.long_interest} short={detail.short_interest} longShare={detail.long_share} shortShare={detail.short_share} />}</details>}
    </div>}
    {!brokerDetail && chartFacts}
    {detail?.resource_reserves&&<details className="resource-reserves" onToggle={event=>setShowResources(event.currentTarget.open)}><summary>Resource Reserves · {english(money(detail.resource_reserves.known))} Model Units · Published Data {english(detail.resource_reserves.at.replace("T"," "))} UTC</summary>{showResources&&<><p>Extraction During the Reporting Period: {english(money(detail.resource_reserves.production))} · New Discoveries: {english(money(detail.resource_reserves.finds))} · Reserve Life: {english(detail.resource_reserves.years===null?"No Current Extraction":`${money(detail.resource_reserves.years)} Years`)}</p><div className="table-scroll"><table><caption>Published National Resource Reserves</caption><thead><tr><th>Country</th><th>Known Reserves</th><th>Extraction</th><th>New Discoveries</th><th>Reserve Life</th><th>Reserve Share</th><th>Extraction Share</th></tr></thead><tbody>{detail.resource_reserves.countries.map(c=><tr key={c.country}><th>{english(c.country)}</th><td>{english(money(c.known))}</td><td>{english(money(c.production))}</td><td>{english(money(c.finds))}</td><td>{english(c.years===null?"No Current Extraction":`${money(c.years)} Years`)}</td><td>{english(money(c.reserve_share*100))} %</td><td>{english(money(c.production_share*100))} %</td></tr>)}</tbody></table></div></>}</details>}
    {tab === "overview" && <div className="financial-metrics">{detail?.metrics.map(m => <article key={m.label} className={typeof m.value === "string" && m.value.length > 55 ? "metric-description" : undefined}><span>{english(metricName(m.label))}</span><strong className={typeof m.value === "number" ? "metric-number" : undefined} title={typeof m.value === "number" ? String(m.value) + " " + (m.unit === "money" ? currencyLabel : m.unit) : undefined} style={{ color: m.color ?? undefined }}>{english(fundamentalValue(m.label, m.value, m.unit, currencyLabel))}{m.change !== null && <small> ({english(money(m.change))} %)</small>}</strong></article>)}</div>}
    {tab === "supply" && kind === "Fund" && <div className="table-scroll"><table><caption>Look-Through Fund Allocations</caption><thead><tr><th>Symbol</th><th>Name</th><th>Type</th><th>Weight</th></tr></thead><tbody>{detail?.allocations.map((a, i) => <tr key={`${a.asset_type}:${a.ticker}:${i}`}><th>{a.ticker}</th><td>{english(a.name)}</td><td>{english(a.asset_type)}</td><td>{english(money(a.weight * 100))} %</td></tr>)}</tbody></table></div>}
    {tab === "supply" && kind !== "Fund" && <div className="table-scroll"><table><caption>Supply Chain · Select a Quantity for Its History</caption><thead><tr>{["Role", "Code", "Name", "Share %", "Company Quantity", "Supply", "Demand", "Inventory", "Shortage %", "Price Pressure %"].map(h => <th key={h}>{english(h)}</th>)}</tr></thead><tbody>{detail?.supply.map(r => <tr key={`${r.role}:${r.code}`}><td>{english(r.role)}</td><th>{r.code}</th><td>{english(r.name)}</td><td>{english(money(r.share * 100))}</td><td><button onClick={() => { setMetric(`${r.role}:${r.code}`); setTab("chart"); }}>{english(money(r.company_qty))}</button></td><td>{english(money(r.supply))}</td><td>{english(money(r.demand))}</td><td>{english(money(r.inventories))}</td><td>{english(money(r.shortage * 100))}</td><td>{english(money(r.pressure * 100))}</td></tr>)}</tbody></table></div>}
    </div></div>{terminal && <aside className="instrument-rail"><section ref={previewElement} className="asset-preview" aria-label={brokerView === "preview" ? "Instrument Price Chart" : "Instrument Preview"} data-instrument={`${kind}:${ticker}`} data-world-day={prices.data ? (world.step??world.trading_days) : undefined} data-price-range={prices.data ? priceRange : undefined}><header className="preview-heading" title={prices.data ? rangeLabel[priceRange] : "Price Preview"}><h4>{kind==="Forex"?quote?.name??english(ticker):ticker}</h4><span>{english(assetLabel(kind))}</span></header><p>{english(detail?.name ?? quote?.name)}</p><div className="preview-quote"><strong>{english(detail||quote?money(detail?.price??quote!.price,kind==="Forex"?6:Math.abs(detail?.price??quote!.price)<1?6:2):"…")} <small>{english(currencyLabel)}</small></strong><span className={change!==undefined&&change<0?"negative":"positive"}>{english(change!==undefined?`${change>0?"+":""}${money(change)} %`:"…")}</span></div><PreviewChart fontFamily={fontFamily} detailed={!!onExpand} data={prices.data} pending={prices.pending} name={`${ticker} · ${brokerView === "preview" ? "Price Chart" : "Price Preview"}`} />{prices.data && <p className="preview-period">{rangeLabel[priceRange]}</p>}<dl className="preview-facts"><div><dt>Country / Market</dt><dd>{english(detail?.region ?? quote?.region ?? "–")}</dd></div><div><dt>Industry</dt><dd>{english(quote?.sector ?? "–")}</dd></div>{detail?.metrics.filter(m=>["Rating","Market Cap"].includes(m.label)).slice(0,2).map(m => <div key={m.label}><dt>{english(previewLabel(m.label))}</dt><dd>{english(typeof m.value === "number" ? compact(m.value) : m.value)}{english(m.unit === "money" ? ` ${currencyLabel}` : m.unit)}</dd></div>)}</dl>{onExpand&&!expanded&&<button className="open-instrument" onClick={onExpand} title="Open Full Details">Open Details ↗</button>}</section>{aside}</aside>}
  </section>;
}

export function Forex({ world, openedPair, exchange }: { world: WorldSummary; openedPair?: ForexRow; exchange?: ReactNode }) {
  const detailElement=useRef<HTMLElement>(null);
  const [pairLabel,setPairLabel]=useState("");const [expanded,setExpanded]=useState(false);
  const [pairResult,setPairResult]=useState<{world:WorldSummary;pair:string;row:ForexPage["rows"][number]}>();
  const [query, setQuery] = useState(""); const [currency, setCurrency] = useState("GLD"); const [pair, setPair] = useState(""); const [offset, setOffset] = useState(0);
  const [sort, setSort] = useState("pair"); const [descending, setDescending] = useState(false);
  const request: ForexRequest = { search: query, currency, sort, descending, offset };
  const key = JSON.stringify(request);
  const [result, setResult] = useState<{ key: string; world: WorldSummary; page: ForexPage }>();
  const [error, setError] = useState(""); const [loading, setLoading] = useState(false);
  useEffect(() => {
    if (!openedPair) return;
    setPair(openedPair.source_pair);
    setPairLabel(openedPair.pair);
    setPairResult({ world, pair: openedPair.source_pair, row: openedPair });
    setExpanded(true);
    // A shortcut is a selection event, not a standing override on each tick.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [openedPair]);
  const cached = readPrepared<ForexPage>("financial_forex", { worldId: world.world_id, request });
  const restored = isRestoredWorld(world);
  const prior = result?.key === key && result.world.world_id === world.world_id && (!restored || result.world === world) ? result : undefined;
  const currentPage = cached?.world_id === world.world_id && cached.step === world.step ? cached : prior?.world === world ? prior.page : undefined;
  const page = currentPage ?? prior?.page;
  useDisplayDemand("forex-page", "financial_forex", { worldId: world.world_id, request }, !expanded);
  useEffect(() => {
    if(expanded){setLoading(false);return;}
    let active = true; setLoading(!page); setError("");
    financialForex(world.world_id, request).then(page => { if (active) setResult({ key, world, page }); }).catch((e: unknown) => { if (active) setError(String(e)); }).finally(() => { if (active) setLoading(false); });
    return () => { active = false; };
  }, [world, key, expanded]);

  const defaultPair = currentPage?.rows[0];
  useEffect(() => {
    if (pair || !defaultPair) return;
    setPair(defaultPair.source_pair);
    setPairLabel(defaultPair.pair);
  }, [pair, defaultPair]);

  const liveRow=currentPage?.rows.find(r=>r.source_pair===pair);
  const priorPair=pairResult?.world.world_id===world.world_id&&pairResult.pair===pair&&(!restored||pairResult.world===world)?pairResult.row:undefined;
  const selectedRow=liveRow??priorPair??page?.rows.find(r=>r.source_pair===pair);
  useEffect(()=>{
    if(!pair||!pairLabel||liveRow||loading)return;
    let active=true;
    financialForex(world.world_id,{search:pairLabel,currency:"",sort:"pair",descending:false,offset:0}).then(p=>{const row=p.rows.find(r=>r.source_pair===pair);if(active&&row&&p.world_id===world.world_id&&p.step===world.step)setPairResult({world,pair,row});}).catch((e:unknown)=>{if(active)setError(String(e));});
    return()=>{active=false;};
  },[world,pair,pairLabel,!!liveRow,loading]);
  const selectedQuote:InvestorQuote|undefined=selectedRow?{ticker:pair,name:selectedRow.pair.replace(/GLD/g,"GD"),asset_type:"Forex",region:selectedRow.quote.replace("GLD","GD"),sector:"",price:selectedRow.rate,change:selectedRow.change_percent,spot_allowed:false,future_allowed:false}:undefined;
  const choose=(value:string)=>{const row=page?.rows.find(r=>r.source_pair===value);if(row){setPairLabel(row.pair);setPairResult({world,pair:value,row});}setPair(value);};
  return <section className={`forex-workspace secondary-market ${expanded?"detail-open":""}`} aria-label="FX Market" aria-busy={loading}>
    {error && <p role="alert" className="notice">{english(error)}</p>}
    <section hidden={expanded} className="fx-strength-strip"><h3>Currency strength vs GD</h3><div className="fx-strengths" aria-label="Currency Strength">{page?.strengths.map(s=><article key={s.code}><span>{s.code==="GLD"?"GD":s.code}</span><strong className={s.relative<0?"negative":"positive"}>{english(money(s.relative))} %</strong></article>)}</div></section>
    <div className={`forex-directory ${pair?"has-preview":""}`} >
    {pair&&<section ref={detailElement} className="secondary-detail" aria-label="Selected Currency Pair">{expanded && <header className="detail-navigation"><button onClick={()=>setExpanded(false)}>← Back to Forex</button></header>}<div className={`market-terminal secondary-terminal ${expanded?"analysis-expanded":""}`}><AssetSheet world={world} broker={expanded ? "detail" : "preview"} expanded={expanded} onExpand={expanded ? undefined : () => setExpanded(true)} kind="Forex" ticker={pair} terminal quote={selectedQuote} currency={selectedRow?.quote.replace("GLD","GD")}/></div></section>}
    <div hidden={expanded} className="forex-list"><header className="secondary-toolbar"><div><h3>Exchange Rates</h3><p>{english(page?money(page.total,0):"…")} Matching Currency Pairs · Simulated Rates</p></div><div className="secondary-filters"><label>Search<input type="search" aria-label="Search FX" placeholder="Currency or Pair" value={query} onChange={e=>{setQuery(e.target.value);setOffset(0);}}/></label><label>Currency Pairs<select aria-label="FX Currency" value={currency} onChange={e=>{setCurrency(e.target.value);setOffset(0);}}><option value="">All Pairs</option>{(page?.currencies??[]).map(c=><option key={c} value={c}>{english(c==="GLD"?"GD":c)}</option>)}</select></label></div></header>
    <div className="table-scroll terminal-data-table forex-table"><table><caption className="sr-only">Exchange Rates</caption><thead><tr>{[["pair","Pair"],["base","Basis"],["quote","Quote Currency"],["rate","Price"],["change_percent","Day %"]].map(([field,text])=><th key={field} aria-sort={sort===field?descending?"descending":"ascending":"none"}><button onClick={()=>{setDescending(sort===field&&!descending);setSort(field);setOffset(0);}}>{english(text)}{english(sort===field?descending?" ↓":" ↑":"")}</button></th>)}</tr></thead><tbody>{page?.rows.map(r=><tr key={r.source_pair} aria-selected={pair===r.source_pair} onClick={()=>choose(r.source_pair)} onDoubleClick={()=>{choose(r.source_pair);setExpanded(true);}}><th><button data-forex={r.source_pair} onClick={()=>{choose(r.source_pair);setExpanded(true);}}>{r.pair.replace(/GLD/g,"GD")} <span className="row-arrow">↗</span></button></th><td>{english(r.base.replace("GLD","GD"))}</td><td>{english(r.quote.replace("GLD","GD"))}</td><td>{english(money(r.rate,6))}</td><td className={r.change_percent<0?"negative":"positive"}>{english(money(r.change_percent))} %</td></tr>)}{!loading&&page&&!page.rows.length&&<tr><td colSpan={5} className="holdings-empty">No matching currency pairs.</td></tr>}</tbody></table></div><Pager offset={offset} total={page?.total??0} loading={loading} onChange={setOffset}/></div></div>
    {exchange}
  </section>;
}

export function Bonds({ world, labels, currencyCodes = {} }: { world: WorldSummary; labels: Record<string, string>; currencyCodes?:Record<string,string> }) {
  const detailElement=useRef<HTMLElement>(null);
  const [request, setRequest] = useState<BondRequest>({ category: "Government", region: "", rating: "", maturity: "", sort: "symbol", descending: false, offset: 0 });
  const [pageResult, setPage] = useState<BondPage>(); const [selected, setSelected] = useState(""); const [error, setError] = useState(""); const [loading, setLoading] = useState(false);
  const page = readPrepared<BondPage>("financial_bonds", { worldId: world.world_id, request }) ?? pageResult;
  useDisplayDemand("bonds", "financial_bonds", { worldId: world.world_id, request }, !selected);
  useEffect(() => {
    if(selected){setLoading(false);return;}
    let active = true; setLoading(true); setError("");
    financialBonds(world.world_id, request).then(p => { if (active) setPage(p); }).catch((e: unknown) => { if (active) setError(String(e)); }).finally(() => { if (active) setLoading(false); });
    return () => { active = false; };
  }, [world, request, selected]);
  useEffect(()=>{if(selected)detailElement.current?.scrollIntoView({block:"start"});},[selected]);
  const patch = (p: Partial<BondRequest>) => setRequest(r => ({ ...r, category: page?.category ?? r.category, region: page?.region ?? r.region, rating: page?.rating ?? r.rating, maturity: page?.maturity ?? r.maturity, offset: 0, ...p }));
  return <section className={`bond-workspace secondary-market ${selected?"detail-open":""}`} aria-label="Bond Offers" aria-busy={loading}>
    {error&&<p role="alert" className="notice">{english(error)}</p>}
    {selected&&<section ref={detailElement} className="secondary-detail" aria-label="Selected Bond"><header className="detail-navigation"><button onClick={()=>setSelected("")}>← Back to Bond Market</button></header><div className="market-terminal secondary-terminal"><AssetSheet world={world} broker="detail" kind="Bond" ticker={selected} currency={currencyCodes[page?.rows.find(b=>b.symbol===selected)?.region??""]}/></div></section>}
    <div hidden={!!selected} className="bond-directory"><header className="secondary-toolbar"><div><h3>Bond Offers</h3><p>Compare issuers, credit ratings and maturities</p></div><div className="secondary-filters bond-filters">{([["category","Category",page?.categories],["region","Region",page?.regions],["rating","Rating",page?.ratings],["maturity","Maturity",page?.maturities]] as const).map(([field,name,values])=><label key={field}>{english(name)}<select aria-label={`Bonds ${english(name)}`} value={page?.[field]??request[field]} disabled={loading} onChange={e=>patch({[field]:e.target.value})}>{values?.map(v=><option key={v} value={v}>{english(labels[v]??({Government:"Government",Corporate:"Companies"} as Record<string,string>)[v]??v)}</option>)}</select></label>)}</div></header>
    <div className="table-scroll terminal-data-table bond-table"><table><caption className="sr-only">Bond offers · Select a symbol to open details</caption><thead><tr>{[["symbol","Symbol"],["issuer","Issuer"],["issuer_type","Type"],["category","Category"],["region","Region"],["rating","Rating"],["price","Price"],["coupon","Coupon %"],["yield_to_maturity","Yield %"],["maturity_years","Maturity Yrs"],["duration","Duration Yrs"],["default_risk","Default Risk %"],["liquidity","Liquidity"]].map(([field,name])=><th key={field} aria-sort={request.sort===field?request.descending?"descending":"ascending":"none"}><button onClick={()=>patch({sort:field,descending:request.sort===field&&!request.descending})}>{english(name)}{english(request.sort===field?request.descending?" ↓":" ↑":"")}</button></th>)}</tr></thead><tbody>{page?.rows.map(b=><tr key={b.symbol} aria-selected={selected===b.symbol} onClick={()=>setSelected(b.symbol)}><th><button data-bond={b.symbol} onClick={()=>setSelected(b.symbol)}>{b.symbol}</button></th><td>{english(b.issuer)}</td><td>{english(b.issuer_type)}</td><td>{english(labels[b.category]??b.category)}</td><td>{english(b.region)}</td><td><span className="rating-badge">{english(b.rating)}</span></td><td>{english(money(b.price))}</td><td>{english(money(b.coupon*100))}</td><td>{english(money(b.yield_to_maturity*100))}</td><td>{english(money(b.maturity_years,1))}</td><td>{english(money(b.duration,1))}</td><td>{english(money(b.default_risk*100))}</td><td>{english(money(b.liquidity*100))} %</td></tr>)}{!loading&&page&&!page.rows.length&&<tr><td colSpan={13} className="holdings-empty">No matching bond offers.</td></tr>}</tbody></table></div>
    <Pager offset={request.offset} total={page?.total??0} loading={loading} onChange={offset=>patch({offset})}/></div>
  </section>;
}
