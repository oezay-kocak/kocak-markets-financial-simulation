import { english } from "./english";
import { useVisibleEffect as useEffect, useElementVisible } from "./Visibility";
import { useState, useRef, useMemo, useCallback, type RefObject } from "react";
import { historySeries, financialMarkets, financialOverview, investorPreview, investorFxPreview, investorView, type BriefQuote, type Country, type FinancialOverview, type ForexRow, type InvestorOrder, type InvestorQuote, type InvestorView, type TradePreview, type WorldSummary } from "./api";
import { HistoryChart } from "./HistoryChart";
import { AssetSheet, Markets, Forex, Bonds } from "./FinancialViews";
import { BROKER_CHART_FONT, ExposureChart } from "./FinanceChart";
import { MarketBrief } from "./MarketBrief";
import { RetainedPane } from "./RetainedPane";
import { Financing } from "./Financing";
import { useDisplayDemand, readPrepared, hasPrepared, isRestoredWorld } from "./display";

import { money } from "./format";
const quantityText = (value: number) => new Intl.NumberFormat("en-US", { maximumFractionDigits: 6 }).format(value);
const isoDate = (date: string) => date.includes(".") ? date.split(".").reverse().join("-") : date;
export function InvestorPanel({ world, busy, onOrder, activeTab, onTabChange, currencies, searchRequested = false }: { world: WorldSummary; busy: boolean; onOrder: (order: InvestorOrder) => Promise<void>; searchRequested?:boolean;activeTab?:string;onTabChange?:(tab:string)=>void;currencies:Country[] }) {
  const [portfolioResult, setPortfolio] = useState<InvestorView>();
  const portfolio = readPrepared<InvestorView>("investor_view", { worldId: world.world_id }) ?? portfolioResult;
  useDisplayDemand("investor", "investor_view", { worldId: world.world_id });
  const [wealthHistory, setWealthHistory] = useState<{ date: string; value: number }[]>([]);
  const [localTab, setLocalTab] = useState("markets");
  const tab=activeTab??localTab;
  const [visited,setVisited]=useState(new Set([tab]));
  useEffect(()=>{setVisited(old=>old.has(tab)?old:new Set([...old,tab]));},[tab]);
  const setTab=(value:string)=>{setLocalTab(value);onTabChange?.(value);};
  const [overviewResult, setOverview] = useState<FinancialOverview>();
  const overview = readPrepared<FinancialOverview>("financial_overview", { worldId: world.world_id }) ?? overviewResult;
  useDisplayDemand("finance-overview", "financial_overview", { worldId: world.world_id }, tab === "portfolio" || !overview);
  const [selection, setSelection] = useState<{ quote: InvestorQuote | undefined; world: WorldSummary }>();
  const selected = selection?.quote;
  const selectQuote = useCallback((quote: InvestorQuote | undefined) => setSelection({ quote, world }), [world]);
  const [marketKind,setMarketKind]=useState("Stock");
  const currencyCodes=useMemo(()=>Object.fromEntries(currencies.map(c=>[c.name,c.code])),[currencies]);
  const currencyFor=(region:string)=>currencyCodes[region]??region;

  const [side, setSide] = useState("BUY"); const [quantity, setQuantity] = useState(1); const [leverage, setLeverage] = useState(1);
  const [previewResult, setPreview] = useState<{ key: string; context: string; world: WorldSummary; value: TradePreview }>();
  const [source, setSource] = useState("GD"); const [target, setTarget] = useState(()=>world.countries[0]?.name??"GD"); const [fxAmount, setFxAmount] = useState(100);
  const [fxResult, setFxReceived] = useState<{ key: string; world: WorldSummary; value: number }>();
  const [error, setError] = useState(""); const [loading, setLoading] = useState(false);
  const [realizedLimit, setRealizedLimit] = useState(20);
  const [portfolioTab, setPortfolioTab] = useState("positions");
  const [portfolioSelection, setPortfolioSelection] = useState(false);
  const [expanded, setExpanded] = useState(false);
  const [briefHome, setBriefHome] = useState(true);
  const [directoryVisited, setDirectoryVisited] = useState(false);
  const [briefFx, setBriefFx] = useState<ForexRow>();
  const atBrief = tab === "markets" && briefHome && !expanded && !searchRequested;
  const brokerView = tab === "markets"
    ? atBrief ? "brief" : expanded ? "instrument-detail" : "market-directory"
    : ["forex", "bonds", "portfolio"].includes(tab) ? tab : undefined;
  const marketTitle = atBrief ? "Market Overview" : ({
    Stock: "Stocks", Index: "Indices", Commodity: "Commodities", Crypto: "Crypto",
    Fund: "Funds & ETFs", Derivative: "Derivatives", Watchlist: "Watchlist",
  } as Record<string, string>)[marketKind] ?? "Markets";
  const browse = (kind: string) => {
    setDirectoryVisited(true);
    setMarketKind(kind);
    setBriefHome(false);
    setExpanded(false);
    setTab("markets");
  };
  const openBriefQuote = (quote: BriefQuote) => {
    if (quote.asset_type === "Forex") {
      const base = quote.name.split("/")[0];
      setBriefFx({ source_pair: quote.ticker, pair: `${base}/GLD`, base, quote: "GLD", rate: quote.price, change_percent: quote.change });
      setTab("forex");
      return;
    }
    selectQuote(quote);
    setExpanded(true);
  };
  useEffect(() => {
    if (searchRequested) {
      setDirectoryVisited(true);
      setBriefHome(false);
      setExpanded(false);
    }
  }, [searchRequested]);
  // A loaded summary must validate selection through the current market list.
  useEffect(()=>{if(isRestoredWorld(world))setExpanded(false);},[world]);
  const portfolioDetail = useRef<HTMLElement>(null);
  useEffect(()=>{if(tab === "portfolio" && portfolioSelection && selected) portfolioDetail.current?.scrollIntoView({block:"start"});},[tab,portfolioSelection,selected]);
  const wealthElement = useRef<HTMLDivElement>(null);
  const marketOrderElement = useRef<HTMLDivElement>(null), portfolioOrderElement = useRef<HTMLDivElement>(null);
  const forexElement = useRef<HTMLDivElement>(null), portfolioFxElement = useRef<HTMLDivElement>(null);
  const orderElement = tab === "portfolio" ? portfolioOrderElement : marketOrderElement;
  const fxElement = tab === "portfolio" ? portfolioFxElement : forexElement;
  const wealthVisible = useElementVisible(wealthElement), orderVisible = useElementVisible(orderElement), fxVisible = useElementVisible(fxElement);
  const [portfolioNewsOpen, setPortfolioNewsOpen] = useState(false);
  const [bondSubscribe, setBondSubscribe] = useState(false);
  // Older P09 saves still contain genuine recent wealth points even though
  // their external analytical archive starts only after the first P10 load.
  const wealthPrefix = (portfolio?.wealth_history ?? []).filter(([, date]) => wealthHistory.length === 0 || isoDate(date) < isoDate(wealthHistory[0].date)).map(([value, date]) => ({ value, date }));
  useEffect(() => {
    let active = true; setError("");
    investorView(world.world_id).then(value => { if (active) setPortfolio(value); }).catch((e: unknown) => { if (active) setError(String(e)); });
    return () => { active = false; };
  }, [world]);
  useEffect(() => {
    let active = true;
    if (tab !== "portfolio" || !wealthVisible) return;
    historySeries(world.world_id, { table: "portfolio_daily", key_column: "date", key: "WORLD", value_column: "net_worth", semantic_type: "level", pixel_budget: 1200 })
      .then(points => { if (active) setWealthHistory(points.map(({ date, value }) => ({ date: date.split("-").reverse().join("."), value }))); })
      .catch((e: unknown) => { if (active) setError(String(e)); });
    return () => { active = false; };
  }, [world, tab, wealthVisible]);
  useEffect(() => {
    if (tab !== "portfolio" && overview) return;
    let active = true;
    financialOverview(world.world_id).then(v => { if (active) setOverview(v); }).catch((e: unknown) => { if (active) setError(String(e)); });
    return () => { active = false; };
  }, [world, tab]);
  async function showPosition(ticker: string, kind?: string) {
    setLoading(true);
    try {
      const page = await financialMarkets(world.world_id, { kind: kind ?? "All", search: ticker, region: "", group: "", sort: "ticker", descending: false, offset: 0 });
      selectQuote(page.rows[0]); setPortfolioSelection(true);
    } catch (e) { setError(String(e)); } finally { setLoading(false); }
  }
  const selectedSide = (side === "BUY" || side === "SELL") && selected?.spot_allowed ? side : (side === "LONG" || side === "SHORT") && selected?.future_allowed ? side : selected?.spot_allowed ? "BUY" : "LONG";
  const ticketContext = JSON.stringify([world.world_id, selected?.asset_type, selected?.ticker, selectedSide, quantity, leverage]);
  const ticketKey = `${ticketContext}:${world.step ?? world.trading_days}:${selected?.price}`;
  const restored = isRestoredWorld(world);
  const preview = previewResult?.context === ticketContext && (!restored || previewResult.world === world) ? previewResult.value : undefined;
  const previewCurrent = previewResult?.key === ticketKey && previewResult.world === world;
  // A retained quote from the previous world may not exist in the loaded one.
  // Let the current market response validate selection before pricing an order.
  const selectionReady = !restored || tab !== "markets" || selection?.world === world;
  const lastPreviewWorld = useRef<WorldSummary | undefined>(undefined);
  useDisplayDemand("order-preview", "investor_preview", selected ? { worldId: world.world_id, ticker: selected.ticker, side: selectedSide, quantity, leverage } : undefined, selectionReady && orderVisible && !!selected && (selected.spot_allowed || selected.future_allowed) && ["markets","portfolio"].includes(tab) && Number.isFinite(quantity) && quantity > 0);
  useEffect(() => {
    let active = true;
    if (!selectionReady || !orderVisible || !selected || (!selected.spot_allowed && !selected.future_allowed) || !["markets","portfolio"].includes(tab) || !Number.isFinite(quantity) || quantity <= 0) return;
    const run = () => {
      investorPreview(world.world_id, selected.ticker, selectedSide, quantity, leverage).then(value => {
        if (active) setPreview({ key: ticketKey, context: ticketContext, world, value });
      }).catch((e: unknown) => { if (active) setError(String(e)); });
    };
    const immediate = isRestoredWorld(world) && lastPreviewWorld.current !== world;
    lastPreviewWorld.current = world;
    const timer = immediate || hasPrepared("investor_preview", { worldId: world.world_id, ticker: selected.ticker, side: selectedSide, quantity, leverage }) ? (run(), undefined) : window.setTimeout(run, 150);
    return () => { active = false; window.clearTimeout(timer); };
  }, [world, selected, selectedSide, quantity, leverage, ticketKey,ticketContext,tab,orderVisible,selectionReady]);
  const canSubmit = selectionReady && !busy && !loading && preview?.is_valid && previewCurrent && selected && (selectedSide === "BUY" || selectedSide === "SELL" ? selected.spot_allowed : selected.future_allowed);
  async function submit() {
    if (!canSubmit || !preview || !selected) return;
    await onOrder(selectedSide === "BUY" || selectedSide === "SELL" ? { action: "spot", ticker: selected.ticker, side: selectedSide, quantity } : { action: "future_open", ticker: selected.ticker, direction: selectedSide, leverage, margin: preview.margin });
  }
  const sourceBalance = portfolio?.cash.find(c => c.currency === source);
  const fxValid = Number.isFinite(fxAmount) && fxAmount > 0 && source !== target && (sourceBalance?.amount ?? 0) >= fxAmount;
  const fxKey = JSON.stringify([world.world_id, source, target, fxAmount]);
  const fxReceived = fxResult?.key === fxKey && (!restored || fxResult.world === world) ? fxResult.value : undefined;
  useDisplayDemand("fx-preview", "investor_fx_preview", { worldId: world.world_id, source, target, amount: fxAmount }, fxValid && fxVisible && ["forex", "portfolio"].includes(tab));
  useEffect(() => {
    let active = true;
    if (!fxValid || !fxVisible || !["forex", "portfolio"].includes(tab)) return;
    const run = () => {
      investorFxPreview(world.world_id, source, target, fxAmount).then(value => { if (active) setFxReceived({ key: fxKey, world, value }); }).catch((e: unknown) => { if (active) setError(String(e)); });
    };
    const timer = hasPrepared("investor_fx_preview", { worldId: world.world_id, source, target, amount: fxAmount }) ? (run(), undefined) : window.setTimeout(run, 150);
    return () => { active = false; window.clearTimeout(timer); };
  }, [world, source, target, fxAmount, fxKey, fxValid, fxVisible, tab]);
  const actions=[...(selected?.spot_allowed?[["BUY","Buy"],["SELL","Sell"]]:[]),...(selected?.future_allowed?[["LONG","Long"],["SHORT","Short"]]:[])];
  const actionName=({BUY:"Buy",SELL:"Sell",LONG:"Open Long",SHORT:"Open Short"} as Record<string,string>)[selectedSide];
  const orderTicket = selected && (<><div ref={orderElement} className="order-ticket">
    <header className="panel-title"><h3>Trade</h3><span>{english(currencyFor(selected.region))}</span></header>
    <p className="order-instrument-name">{english(selected.name)}</p>
    {portfolio?.positions.filter(p=>p.ticker===selected.ticker).map(p=><div className="position-snapshot" key={p.ticker}><span>Your Position · {english(quantityText(p.quantity))} Units</span><strong className={p.pnl_local<0?"negative":"positive"}>{english(money(p.pnl_local))} {english(currencyFor(p.region))} · {english(money(p.pnl_percent))} %</strong></div>)}
    {!actions.length?<p>This index cannot be traded directly.</p>:<>
      <div className="order-entry"><div className="order-sides" role="group" aria-label="Order Side">{actions.map(([id,label])=><button key={id} aria-pressed={selectedSide===id} disabled={busy} onClick={()=>setSide(id)}>{english(label)}</button>)}</div>
      <div className="settings investor-controls"><label>Units / Contracts<input type="number" min="0" step="any" value={Number.isFinite(quantity)?quantity:""} disabled={busy} onChange={e=>setQuantity(e.target.valueAsNumber)}/></label>
      {selected.future_allowed&&<label>Leverage<select value={leverage} disabled={busy} onChange={e=>setLeverage(Number(e.target.value))}>{[1,2,3,4,5].map(n=><option key={n} value={n}>{n}×</option>)}</select></label>}</div>
      </div><div className="order-checkout" aria-busy={!!preview && !previewCurrent}><dl className="order-estimate"><div><dt>Order Value</dt><dd>{english(selectionReady&&preview?`${money(preview.notional)} ${currencyFor(preview.region)}`:"…")}</dd></div>
      {(selectedSide==="LONG"||selectedSide==="SHORT")&&selectionReady&&preview&&<div><dt>Margin</dt><dd>{english(money(preview.margin))} {english(currencyFor(preview.region))}</dd></div>}
      <div><dt>GD Reserve</dt><dd>{english(money(world.player_cash_gd))} GD</dd></div></dl>
      {selectionReady&&preview&&<div className="order-validation" role="status"><span>Price {english(money(preview.price,4))} {english(currencyFor(preview.region))} · GD Equivalent {english(money(preview.reserve_cost??0))}</span>{preview.liquidation_price!==null&&<span>Liquidation Price {english(money(preview.liquidation_price))}</span>}{preview.payout_hint!==null&&<span>CDS Default Payout {english(money(preview.payout_hint))} {english(currencyFor(preview.region))}</span>}{!preview.is_valid&&<strong>{english(preview.message)}</strong>}</div>}
      <button className={`order-submit ${selectedSide==="SELL"||selectedSide==="SHORT"?"sell":""}`} disabled={!canSubmit} onClick={()=>void submit()}>{english(actionName)}</button></div>
      <details className="execution-note"><summary>Settlement Details</summary><p className="muted">Settled in {english(currencyFor(selected.region))}. If the balance is insufficient, the GD reserve is checked as a complete alternative. Execution uses the price available at that time.</p></details>
    </>}
    </div>{tab==="markets"&&<section className="rail-news" aria-label="World and Portfolio News"><h3>World &amp; Portfolio</h3>{portfolio?.news.length?portfolio.news.slice(-2).reverse().map(([date,text],i)=><article key={`${date}:${i}`}><p>{english(text)}</p><time>{english(date)}</time></article>):<p className="muted">New stories appear as the simulation runs.</p>}</section>}</>);
  const exchangeTicket = (element: RefObject<HTMLDivElement | null>) => portfolio && (
    <section className="exchange-ticket" aria-label="Currency exchange">
      <h3>Currency exchange</h3>
      <div ref={element} className="settings investor-controls"><label>From<select value={source} disabled={busy} onChange={e => setSource(e.target.value)}>{portfolio.cash.filter(c => c.can_exchange).map(c => <option key={c.currency} value={c.currency}>{english(currencyFor(c.currency))}{english(c.currency!=="GD"?` · ${c.currency}`:"")}</option>)}</select></label>
        <label>To<select value={target} disabled={busy} onChange={e => setTarget(e.target.value)}>{portfolio.cash.filter(c => c.can_exchange).map(c => <option key={c.currency} value={c.currency}>{english(currencyFor(c.currency))}{english(c.currency!=="GD"?` · ${c.currency}`:"")}</option>)}</select></label>
        <label>Amount<input type="number" min="0" step="any" disabled={busy} value={Number.isFinite(fxAmount) ? fxAmount : ""} onChange={e => setFxAmount(e.target.valueAsNumber)} /></label>
        <button disabled={busy || !fxValid} onClick={() => void onOrder({ action: "currency_exchange", source, target, amount: fxAmount })}>Exchange Currency</button>
      </div><p className="exchange-estimate">Available: {english(money(sourceBalance?.amount ?? 0))} {english(currencyFor(source))}{english(fxValid && fxReceived !== undefined ? ` · Preview: ${money(fxReceived)} ${currencyFor(target)}` : "")}</p>
    </section>
  );
  return <section aria-label="Trading and Portfolio" data-broker-view={brokerView} className={`investor-panel finance-${tab} ${tab === "portfolio" ? "portfolio-workspace" : ""}`}>
    <header className="workspace-heading" hidden={brokerView === "instrument-detail"}><div><h2>{english(({ markets: marketTitle, forex: "FX", bonds: "Bond Market", portfolio: "My Portfolio" } as Record<string,string>)[tab])}</h2></div><span className="market-session"><i /> {english(world.running ? "Simulation Running" : "Simulation Paused")}</span></header>
    <nav hidden={tab === "portfolio"} className="finance-tabs asset-class-tabs" aria-label="Financial Markets">
      <button aria-pressed={tab === "markets" && briefHome} onClick={() => {setBriefHome(true);setExpanded(false);setTab("markets");}}>Overview</button>
      {[["Stock","Stocks"],["Index","Indices"],["bonds","Bonds"],["forex","FX"],["Commodity","Commodities"],["Crypto","Crypto"],["Fund","Funds"]].map(([id,name]) => {
        const secondary = id === "bonds" || id === "forex";
        return <button key={id} aria-pressed={secondary ? tab===id : tab==="markets"&&!briefHome&&marketKind===id} onClick={() => secondary ? setTab(id) : browse(id)}>{english(name)}</button>;
      })}
      <button className="portfolio-tab" aria-pressed={tab==="portfolio"} onClick={()=>setTab("portfolio")}>Portfolio</button>
    </nav>
    {error && <p role="alert" className="notice">{english(error)}</p>}
    {portfolio && !["markets","portfolio","forex","bonds"].includes(tab) && <div className="world-counts">
      <article><strong>{english(money(portfolio.net_worth_gd))} GD</strong><span>Net Worth After Debt</span></article>
      <article><strong>{english(money(portfolio.unrealized_pnl_gd))} GD</strong><span>Unrealized Securities P&L · {english(money(portfolio.unrealized_pnl_percent))} %</span></article>
      <article><strong>{english(money(portfolio.gross_exposure_gd))} GD</strong><span>Market Exposure Including Leveraged Positions</span></article>
    </div>}
    <RetainedPane active={atBrief} world={world}>{snapshot =>
      <MarketBrief world={snapshot} onBrowse={() => browse("Stock")} onOpen={openBriefQuote} />
    }</RetainedPane>
    <div className={`market-terminal ${tab === "portfolio" ? "portfolio-analysis" : ""} ${expanded && tab === "markets" ? "analysis-expanded" : ""}`} hidden={tab !== "markets" || atBrief}>
      <div className="market-pane" hidden={tab !== "markets" || expanded || atBrief}>{(directoryVisited||searchRequested)&&<RetainedPane active={tab==="markets"&&!expanded&&!atBrief} world={world}>{world=><Markets kind={marketKind} onKindChange={setMarketKind} currencyCodes={currencyCodes} world={world} selected={selected} onSelect={selectQuote} onOpen={()=>setExpanded(true)} labels={overview?.labels ?? {}} />}</RetainedPane>}</div>

      <div className="market-analysis">{selected ? <RetainedPane active={tab === "markets" && !atBrief} world={world}>{world => <AssetSheet key={`${world.world_id}:${selected.asset_type}:${selected.ticker}`} world={world} kind={selected.asset_type} ticker={selected.ticker} quote={selected} currency={selected.asset_type === "Index" ? "pts" : currencyFor(selected.region)} terminal={tab === "markets"} aside={expanded ? orderTicket : undefined} expanded={expanded} backLabel={briefHome ? "Market Overview" : undefined} onExpand={tab === "markets" ? () => setExpanded(old => !old) : undefined} />}</RetainedPane> : <section className="instrument-empty"><span>↗</span><h3>Your Next View of the Market</h3><p>Select an instrument. Details, price preview and trading appear here.</p></section>}</div>
    </div>
    {(visited.has("forex") || tab === "forex") && <RetainedPane active={tab === "forex"} world={world}>{world =>
      <Forex world={world} openedPair={briefFx} exchange={exchangeTicket(forexElement)} />
    }</RetainedPane>}
    {(visited.has("bonds") || tab === "bonds") && <RetainedPane active={tab === "bonds"} world={world}>{snapshot =>
      <div className="bond-screen">
        <nav className="bond-mode finance-tabs" aria-label="Bond market views">
          <button aria-pressed={!bondSubscribe} onClick={() => setBondSubscribe(false)}>Bond Offers</button>
          <button aria-pressed={bondSubscribe} onClick={() => setBondSubscribe(true)}>Subscribe to a Bond</button>
        </nav>
        <RetainedPane active={!bondSubscribe} world={snapshot}>{world =>
          <Bonds world={world} labels={overview?.labels ?? {}} currencyCodes={currencyCodes} />
        }</RetainedPane>
        <RetainedPane active={bondSubscribe} world={snapshot}>{world =>
          <Financing world={world} busy={busy} onOrder={onOrder} currencyCodes={currencyCodes} />
        }</RetainedPane>
      </div>
    }</RetainedPane>}
    {portfolio && (visited.has("portfolio") || tab === "portfolio") && <div hidden={tab !== "portfolio"} className={`portfolio-content ${portfolioSelection?"holding-selected":""}`}>
      <div hidden={portfolioSelection} className="portfolio-kpis"><article><span>Net Worth</span><strong>{english(money(portfolio.net_worth_gd))} GD</strong></article><article><span>Cash Reserve</span><strong>{english(money(world.player_cash_gd))} GD</strong></article><article><span>Securities</span><strong>{english(money(portfolio.total_value_gd))} GD</strong></article><article><span>Unrealized P&amp;L</span><strong className={portfolio.unrealized_pnl_gd<0?"negative":"positive"}>{english(money(portfolio.unrealized_pnl_gd))} GD</strong></article></div>
      <div hidden={portfolioSelection} className="portfolio-overview">
        <article className="portfolio-performance">
          <header className="portfolio-value"><div><p className="eyebrow">RECORDED DAILY VALUES</p><h3>Portfolio Performance</h3><span>Net Worth in GD</span></div></header>
          <div ref={wealthElement} className="wealth-history"><HistoryChart fontFamily={BROKER_CHART_FONT} name="Net Worth in GD" points={[...wealthPrefix, ...wealthHistory]} color="#6597ff" /></div>
          <p className="chart-hint">Actual Net Worth in GD · Recorded Daily Data</p>
        </article>
        <aside className="portfolio-balance"><header className="panel-title"><h3>Risk &amp; Accounts</h3><span>GD</span></header><dl className="balance-facts">
          <div><dt>Gross Exposure</dt><dd>{english(money(portfolio.gross_exposure_gd))}</dd></div><div><dt>Leveraged Exposure</dt><dd>{english(money(portfolio.leveraged_exposure_gd))}</dd></div><div><dt>Loans</dt><dd>{english(overview ? money(overview.portfolio.loans_gd) : "…")}</dd></div></dl>
          <div className="portfolio-counts"><div><strong>{portfolio.positions.length}</strong><span>Securities</span></div><div><strong>{portfolio.futures.length}</strong><span>Leveraged Positions</span></div></div><button className="balance-action" onClick={()=>setPortfolioTab("cash")}>Accounts &amp; Financing <span>↗</span></button>
        </aside>
      </div>
      <section hidden={portfolioSelection} className="portfolio-holdings" aria-label="Portfolio Holdings">
        <header className="holdings-heading"><h3>Your Portfolio</h3><span>Holdings and Settlement</span></header>
        <div className="section-tabs" role="tablist" aria-label="Portfolio Sections">{[["positions","Securities"],["futures","Leveraged Positions"],["bonds","Bonds"],["cash","Accounts & Financing"],["exposure","Exposure"],["activity","Activity"]].map(([id,label])=><button key={id} role="tab" aria-selected={portfolioTab===id} onClick={()=>setPortfolioTab(id)}>{english(label)}{id==="positions"&&<span>{portfolio.positions.length}</span>}{id==="futures"&&<span>{portfolio.futures.length}</span>}</button>)}</div>
        <div className="portfolio-tab-body" data-portfolio-tab={portfolioTab}>
        {portfolioTab === "positions" && <><div className="table-scroll portfolio-positions"><table><caption>Securities Holdings</caption><thead><tr><th>Instrument</th><th>Holdings</th><th>Cost Basis</th><th>Price</th><th>Market Value</th><th>P&L</th><th/></tr></thead><tbody>{portfolio.positions.map(p=><tr key={p.ticker}><th scope="row"><button onClick={()=>void showPosition(p.ticker,p.asset_type)}>{p.ticker} <span>· {english(p.name)}</span></button><small>{english(p.region)} · {english(overview?.labels[p.sector] ?? p.sector)} · {english(p.asset_type)} · {overview?.portfolio.positions[p.ticker]?.mode}{overview?.portfolio.positions[p.ticker]?.expiry ? ` · Due ${overview.portfolio.positions[p.ticker].expiry}` : ""}</small></th><td>{english(quantityText(p.quantity))}</td><td>{english(money(p.average_price))}<small>{english(currencyFor(p.region))}</small></td><td>{english(money(p.last_price))}<small>{english(currencyFor(p.region))}</small></td><td>{english(money(p.value_local))}<small>{english(currencyFor(p.region))}</small></td><td className={p.pnl_local<0 ? "negative" : "positive"}>{english(money(p.pnl_local))} {english(currencyFor(p.region))}<small className={p.pnl_local<0 ? "negative" : "positive"}>{english(money(p.pnl_percent))} %</small></td><td><button disabled={busy} onClick={()=>void onOrder({action:"spot",ticker:p.ticker,side:"SELL",quantity:p.quantity})}>Sell All</button></td></tr>)}{!portfolio.positions.length && <tr><td colSpan={7} className="holdings-empty">No securities in the portfolio yet.</td></tr>}</tbody></table></div><p className="table-hint">Select a security for price details and trading · Values are in the instrument currency</p></>}
        {portfolioTab === "futures" && <>      <div className="table-scroll"><table><caption>Leveraged Positions</caption><thead><tr><th>Position</th><th>Name</th><th>Type</th><th>Industry</th><th>Units</th><th>Value</th><th>Margin</th><th>Cost Basis</th><th>Price</th><th>P&L</th><th>Liquidation</th><th>Maturity</th><th /></tr></thead><tbody>{portfolio.futures.map(p => <tr key={p.position_id}><th scope="row"><button onClick={() => void showPosition(p.ticker)}>{p.ticker} {english(p.direction)} {p.leverage}×</button></th><td>{english(overview?.portfolio.futures[p.position_id]?.name)}</td><td>{english(overview?.portfolio.futures[p.position_id]?.asset_type)}</td><td>{english(overview?.portfolio.futures[p.position_id]?.sector)}</td><td>{english(quantityText(p.size))}</td><td>{english(money(overview?.portfolio.futures[p.position_id]?.value ?? 0))} {english(currencyFor(p.region))}</td><td>{english(money(p.margin))} {english(currencyFor(p.region))}</td><td>{english(money(p.entry_price))}</td><td>{english(money(overview?.portfolio.futures[p.position_id]?.price ?? p.last_price))}</td><td>{english(money(overview?.portfolio.futures[p.position_id]?.pnl ?? p.pnl_local))} {english(currencyFor(p.region))}</td><td>{english(money(p.liquidation_price))}</td><td>{english(p.expires_at ?? "unbefristet")}</td><td><button disabled={busy} onClick={() => void onOrder({ action: "future_close", position_id: p.position_id })}>Close</button></td></tr>)}{!portfolio.futures.length && <tr><td colSpan={13} className="holdings-empty">No open leveraged positions.</td></tr>}</tbody></table></div>
</>}
        {portfolioTab === "bonds" && <>      <div className="table-scroll"><table><caption>Bond Holdings</caption><thead><tr>{["Type", "Issuer", "Region", "Nominal", "Market Cap", "Coupon %", "Remaining Maturity Yrs", "Duration Yrs", "Yield %", "Rating", "Default Risk %", "Meta"].map(h => <th key={h}>{english(h)}</th>)}</tr></thead><tbody>{overview?.portfolio.owned_bonds.map((b, i) => <tr key={i}><td>{english(b.bond_type)}</td><th>{english(b.issuer)}</th><td>{english(b.region)}</td><td>{english(money(b.nominal))}</td><td>{english(money(b.market_value))}</td><td>{english(money(b.coupon * 100))}</td><td>{english(money(b.remaining_years, 1))}</td><td>{english(money(b.duration, 1))}</td><td>{english(money(b.yield_to_maturity * 100))}</td><td>{english(b.rating)}</td><td>{english(money(b.default_risk * 100))}</td><td>{english(b.meta)}</td></tr>)}{!overview?.portfolio.owned_bonds.length && <tr><td colSpan={12} className="holdings-empty">No subscribed bonds in the portfolio.</td></tr>}</tbody></table></div>
</>}
        {portfolioTab === "cash" && <>      <div className="table-scroll"><table><caption>Currency Accounts and Existing Loans</caption><thead><tr><th>Currency</th><th>Balance</th><th>Debt</th><th>Balance in GD</th><th>Strength</th></tr></thead><tbody>{portfolio.cash.filter(c => c.amount !== 0 || c.debt !== 0).map(c => <tr key={c.currency}><th scope="row">{english(c.currency)}</th><td>{english(money(c.amount))}</td><td>{english(money(c.debt))}</td><td>{english(money(c.amount_gd))}</td><td>{english(money(c.strength, 4))}</td></tr>)}</tbody></table></div>
</>}
        <div className="account-forms" hidden={portfolioTab !== "cash"}>
          {portfolioTab === "cash" && exchangeTicket(portfolioFxElement)}
          {(visited.has("portfolio") || tab === "portfolio") && <RetainedPane active={tab === "portfolio" && portfolioTab === "cash"} world={world}>{world =>
            <Financing world={world} busy={busy} onOrder={onOrder} currencyCodes={currencyCodes} loans />
          }</RetainedPane>}
        </div>
        {portfolioTab === "exposure" && <div className="portfolio-exposure">      <header className="panel-title"><h3>Geographic Exposure</h3><span>Market Values in GD</span></header>
      <ExposureChart fontFamily={BROKER_CHART_FONT} name="Regional Exposure in GD" values={overview?.portfolio.region_chart ?? []} />
      <div className="table-scroll"><table><caption>Exposure by Region, Industry and Asset Class</caption><thead><tr><th>Group</th><th>Name</th><th>Value in GD</th><th>Share %</th></tr></thead><tbody>{overview?.portfolio.exposures.map(e => <tr key={`${e.bucket}:${e.name}`}><td>{english(e.bucket)}</td><th>{english(e.name)}</th><td>{english(money(e.value))}</td><td>{english(money(e.share))}</td></tr>)}</tbody></table></div>
</div>}
        {portfolioTab === "activity" && <div className="portfolio-activity">      {portfolio.realized.length > 0 && <><div className="table-scroll"><table><caption>Realized Transactions in GD</caption><thead><tr><th>Date</th><th>P&L / Coupon</th></tr></thead><tbody>{portfolio.realized.slice(-realizedLimit).reverse().map(([date, amount], i) => <tr key={i}><td>{english(date.slice(0, 10))}</td><td>{english(money(amount))} GD</td></tr>)}</tbody></table></div>{realizedLimit < portfolio.realized.length && <button onClick={() => setRealizedLimit(realizedLimit + 100)}>Earlier Transactions</button>}</>}
      <details open={portfolioNewsOpen} onToggle={event=>setPortfolioNewsOpen(event.currentTarget.open)}><summary>World and Portfolio News</summary>{portfolioNewsOpen && <div className="portfolio-news-list">{portfolio.news.map(([date, text], i) => <p key={i} className="investor-news"><strong>{english(date)}</strong> {english(text)}</p>)}</div>}</details>{!portfolio.realized.length && <p className="holdings-empty">No realized transactions yet.</p>}</div>}
      </div></section>
      {portfolioSelection && selected && <section ref={portfolioDetail} className="portfolio-detail" aria-label="Selected Holding"><header className="detail-navigation"><button onClick={()=>setPortfolioSelection(false)}>← Back to Portfolio</button></header><div className="market-terminal portfolio-inspector"><RetainedPane active={tab === "portfolio"} world={world}>{world=><AssetSheet key={`${world.world_id}:${selected.asset_type}:${selected.ticker}`} world={world} kind={selected.asset_type} ticker={selected.ticker} quote={selected} currency={currencyFor(selected.region)} terminal aside={orderTicket} broker="detail" expanded={false}/>}</RetainedPane></div></section>}

    </div>}
  </section>;
}
