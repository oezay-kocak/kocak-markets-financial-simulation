import { useRef, useState, type KeyboardEvent } from "react";
import {
  financialMarketBrief, type BriefQuote, type BriefSelection, type MarketBriefData, type WorldSummary,
} from "./api";
import { isRestoredWorld, readPrepared, useDisplayDemand } from "./display";
import { english } from "./english";
import { FinanceChart } from "./FinanceChart";
import { assetLabel } from "./FinancialViews";
import { money } from "./format";
import { useElementVisible, useVisibleEffect } from "./Visibility";
import { DAY_HOURS, WEEK_HOURS, usePriceHistory } from "./usePriceHistory";

const ranks = [["gainers", "Gainers"], ["losers", "Losers"], ["largest", "Largest"], ["watchlist", "Watchlist"]] as const;
const groups = [
  { title: "Major indices", types: ["Index"] },
  { title: "Currencies vs GD", types: ["Forex"] },
  { title: "Market leaders", types: ["Stock", "Commodity", "Crypto"] },
];
const ranges = [[24, "1D"], [168, "7D · 1H"], [22, "1M"], [132, "6M"], [264, "1Y"]] as const;
const compact = new Intl.NumberFormat("en-US", { notation: "compact", maximumFractionDigits: 2 });
const priceText = (q: BriefQuote) => money(q.price, q.asset_type === "Forex" || Math.abs(q.price) < 1 ? 6 : 2);
const changeText = (n: number) => (n > 0 ? "+" : "") + money(n) + "%";
const changeClass = (n: number) => n > 0 ? "brief-gain" : n < 0 ? "brief-loss" : "brief-muted";
const keyOf = (q: BriefQuote) => q.asset_type + ":" + q.ticker;
const isQuote = (q: BriefQuote, selection?: BriefSelection) =>
  q.asset_type === selection?.kind && q.ticker === selection.ticker;

export function MarketBrief({ world, onBrowse, onOpen }: {
  world: WorldSummary;
  onBrowse: () => void;
  onOpen: (quote: BriefQuote) => void;
}) {
  const [selection, setSelection] = useState<BriefSelection>();
  const [rank, setRank] = useState<typeof ranks[number][0]>("largest");
  const [range, setRange] = useState<number>(22);
  const [mode, setMode] = useState("Line");
  const [showChartTools, setShowChartTools] = useState(false);
  const [snapshot, setSnapshot] = useState<{ world: WorldSummary; data: MarketBriefData }>();
  const [quoteError, setQuoteError] = useState("");
  const chartElement = useRef<HTMLElement>(null);
  const chartVisible = useElementVisible(chartElement);
  const briefArgs = { worldId: world.world_id, selection };
  const sameWorld = snapshot?.world.world_id === world.world_id;
  const restored = isRestoredWorld(world);
  const previous = sameWorld && (!restored || snapshot?.world === world) ? snapshot?.data : undefined;
  const prepared = readPrepared<MarketBriefData>("financial_market_brief", briefArgs);
  const data = prepared?.step === world.step ? prepared : previous;

  useDisplayDemand("market-brief", "financial_market_brief", briefArgs);
  useVisibleEffect(() => {
    let active = true;
    setQuoteError("");
    financialMarketBrief(world.world_id, selection).then(data => {
      if (active && data.world_id === world.world_id && data.step === world.step) setSnapshot({ world, data });
    }).catch((error: unknown) => { if (active) setQuoteError(String(error)); });
    return () => { active = false; };
  }, [world, selection]);

  const ranked = data?.[rank] ?? [];
  const explicit = data && [data.selected, ...data.benchmarks, ...data.gainers, ...data.losers, ...data.largest, ...data.watchlist]
    .find(q => q && isQuote(q, selection));
  const quote = explicit || data?.benchmarks[0] || data?.largest[0];
  const kind = quote?.asset_type;
  const ticker = quote?.ticker;
  const prices = usePriceHistory(world, kind, ticker, range, chartVisible, "market-brief-chart");
  const chart = prices.data;
  const chartKey = `${world.world_id}:${kind}:${ticker}:${prices.range}`;
  const hasCandles = !!chart?.candles.length;
  const chartMode = hasCandles ? mode : "Line";

  const choose = (q: BriefQuote) => setSelection({ kind: q.asset_type, ticker: q.ticker });
  const detailsOnEnter = (event: KeyboardEvent<HTMLButtonElement>, q: BriefQuote) => {
    if (event.key !== "Enter") return;
    event.preventDefault();
    choose(q);
    onOpen(q);
  };
  const showCap = rank === "largest";
  return <section className="market-brief" aria-label="Market Brief" data-quote-step={data?.step}>
    {quoteError && <p role="alert" className="notice">{english(quoteError)}</p>}
    {!data && !quoteError && <p className="brief-muted" role="status">Loading market overview…</p>}
    <div className="brief-benchmarks" aria-label="Market benchmarks">
      {groups.map(({ title, types }) => {
        const quotes = data?.benchmarks.filter(q => types.includes(q.asset_type)) ?? [];
        return <section className="brief-benchmark-group" key={title} aria-label={title}>
          <h3>{title}</h3>
          <div className="brief-quotes" style={{ "--quote-count": Math.max(1, quotes.length) } as React.CSSProperties}>
          {quotes.map(q => <button key={keyOf(q)} type="button" className="brief-benchmark" data-brief-quote={keyOf(q)}
            aria-pressed={!!quote && keyOf(quote) === keyOf(q)}
            title={`${english(q.name)} · ${priceText(q)} ${q.unit}${q.market_cap_gd == null ? "" : ` · Market cap ${compact.format(q.market_cap_gd)} GD`}`}
            onClick={() => choose(q)} onKeyDown={event => detailsOnEnter(event, q)}>
            <span className="brief-benchmark-name">{q.asset_type === "Index" ? english(q.region) : english(q.name)}</span>
            <span className="brief-quote-numeric">{priceText(q)} <small>{q.unit}</small></span>
            <span className={`brief-quote-change ${changeClass(q.change)}`}>{changeText(q.change)}</span>
            {(q.asset_type === "Stock" || q.asset_type === "Crypto") && <small className="brief-quote-type">{q.asset_type}</small>}
          </button>)}
          </div>
          {data && !quotes.length && <p className="brief-muted">No quotes available.</p>}
        </section>;
      })}
    </div>

    <div className="brief-workspace">
      <section className="brief-chart" ref={chartElement} aria-label="Selected market chart" data-chart-instrument={quote && keyOf(quote)} data-price-range={chart ? prices.range : undefined}>
        <header className="brief-chart-heading">
          <div>
            <p className="brief-muted">{quote ? `${assetLabel(quote.asset_type)} · ${english(quote.region)}` : "Price chart"}</p>
            <h3>{quote ? english(quote.name) : "Select an instrument"}</h3>
            {quote && <div className="brief-chart-quote">
              <strong>{priceText(quote)} <small>{quote.unit}</small></strong>
              <span className={changeClass(quote.change)}>{changeText(quote.change)} <small>Today</small></span>
            </div>}
          </div>
          {quote && <button type="button" className="brief-link" onClick={() => onOpen(quote)}>Instrument details <span aria-hidden="true">↗</span></button>}
        </header>
        {quote && <>
          <div className="brief-chart-tools">
            <div role="group" aria-label="Chart range">{ranges.map(([value, text]) =>
              <button type="button" key={value} aria-pressed={(chart ? prices.range : range) === value} onClick={() => setRange(value)}>{text}</button>
            )}</div>
            <div className="chart-style-switch" role="group" aria-label="Price chart style">
              <button type="button" aria-pressed={mode === "Line"} onClick={() => setMode("Line")}>Line</button>
              <button type="button" aria-pressed={mode === "Candle"} onClick={() => {
                setMode("Candle");
                if (!hasCandles && range !== DAY_HOURS && range !== WEEK_HOURS) setRange(WEEK_HOURS);
              }}>Candles</button>
            </div>
            <button type="button" aria-pressed={showChartTools} onClick={() => setShowChartTools(open => !open)}>Navigator</button>
          </div>
          <FinanceChart data={chart} mode={chartMode} indicators={[]} name={english(quote.name)} zoomKey={chartKey + ":" + chartMode}
            fontFamily="Inter, Segoe UI, sans-serif" showNavigator={showChartTools} pending={prices.pending} emptyLabel="No recorded price movement yet." />
          {mode === "Candle" && !hasCandles && !prices.pending
            ? <p className="chart-hint">Candles appear when live open, high, low and close prices are available.</p>
            : chart?.interval === "Aggregate history" && <p className="chart-hint">{chartMode === "Candle" ? "Live Candles" : "Includes Aggregate Historical Closes"}</p>}
          {prices.error && <p className="notice" role="alert">{english(prices.error)}</p>}
        </>}
      </section>

      <section className="brief-stocks" aria-label="Stock rankings">
        <header><h3>Stocks in focus</h3><button className="brief-link" type="button" onClick={onBrowse}>All stocks <span aria-hidden="true">↗</span></button></header>
        <div className="brief-ranks" role="group" aria-label="Stock ranking">
          {ranks.map(([id, label]) => <button type="button" key={id} aria-pressed={rank === id} onClick={() => setRank(id)}>{label}</button>)}
        </div>
        <table>
          <caption className="sr-only">{ranks.find(([id]) => id === rank)?.[1]} · Stocks</caption>
          <colgroup>
            <col style={{ width: showCap ? "42%" : "53%" }} />
            <col style={{ width: "25%" }} />
            <col style={{ width: showCap ? "16%" : "22%" }} />
            {showCap && <col style={{ width: "17%" }} />}
          </colgroup>
          <thead><tr><th scope="col">Company</th><th scope="col">Last</th><th scope="col">Day %</th>{showCap && <th scope="col">Cap · GD</th>}</tr></thead>
          <tbody>
            {ranked.map(q => <tr key={keyOf(q)} className={quote && keyOf(quote) === keyOf(q) ? "brief-selected" : ""}>
              <th scope="row"><button type="button" data-brief-quote={keyOf(q)} aria-pressed={!!quote && keyOf(quote) === keyOf(q)}
                onClick={() => choose(q)} onKeyDown={event => detailsOnEnter(event, q)}>
                <strong title={english(q.name)}>{english(q.name)}</strong><span>{q.ticker}</span>
              </button></th>
              <td title={`${priceText(q)} ${q.unit}`}>{priceText(q)} <small>{q.unit}</small></td>
              <td className={changeClass(q.change)}>{changeText(q.change)}</td>
              {showCap && <td>{q.market_cap_gd !== null ? compact.format(q.market_cap_gd) : "—"}</td>}
            </tr>)}
          </tbody>
        </table>
        {data && !ranked.length && <p className="brief-empty" role="status">{rank === "watchlist" ? "No stocks on the watchlist." : "No stocks match this ranking yet."}</p>}
      </section>
    </div>
  </section>;
}
