import { english } from "./english";
import { useVisibleEffect as useEffect, useElementVisible } from "./Visibility";
import { useRef, useState } from "react";
import * as echarts from "echarts/core";
import { PieChart } from "echarts/charts";
import { TooltipComponent, LegendComponent } from "echarts/components";
import { CanvasRenderer } from "echarts/renderers";
import { macroOverview, countryDetail, countryCharts, countryMetric, type Country, type MacroView, type CountryDetail, type CountryChart, type RegionalDetail, type WorldSummary } from "./api";
import { HistoryChart } from "./HistoryChart";
import { BROKER_CHART_FONT } from "./FinanceChart";

echarts.use([PieChart, TooltipComponent, LegendComponent, CanvasRenderer]);
const colors = ["#6597ff", "#8de8c1", "#a69af4", "#d4b27a", "#f39a91", "#90baf5", "#bad996"];
const number = (v: number, digits = 2) => new Intl.NumberFormat("en-US", { maximumFractionDigits: digits, minimumFractionDigits: digits }).format(v);
const pct = (v: number | null) => v == null ? "No Comparison Yet" : `${number(v * 100)} %`;
interface Slice { name: string; value: number; color: string }
function Composition({ values, name }: { values: Slice[]; name: string }) {
  const element = useRef<HTMLDivElement>(null); const chartVisible=useElementVisible(element);
  useEffect(() => {
    if (!chartVisible || !element.current || values.length === 0) return;
    const chart = echarts.init(element.current);
    chart.setOption({ animation: false, textStyle: { fontFamily: BROKER_CHART_FONT }, tooltip: { trigger: "item", formatter: "{b}: {d}%" }, legend: { bottom: 0, textStyle: { color: "#a7b4c6" } }, series: [{ name, type: "pie", radius: ["35%", "65%"], center: ["50%", "42%"], label: { color: "#dce7f4", formatter: "{d}%" }, data: values.map(s => ({ name: english(s.name), value: s.value, itemStyle: { color: s.color } })) }] });
    const observer = new ResizeObserver(() => chart.resize()); observer.observe(element.current);
    return () => { observer.disconnect(); chart.dispose(); };
  }, [values, name, chartVisible]);
  return <div className="composition-chart" role="img" aria-label={english(name)}><div ref={element} className="chart-canvas" />{values.length === 0 && <p className="empty">No allocation available.</p>}</div>;
}
function Cards({ values }: { values: [string, string, string?][] }) {
  return <div className="world-counts">{values.map(([title, value, hint]) => <article key={title} title={english(hint)}><strong>{english(value)}</strong><span>{english(title)}</span>{hint && <small>{english(hint)}</small>}</article>)}</div>;
}
function SocietyPolitics({ detail }: { detail: CountryDetail }) {
  const s = detail.society; const p = detail.politics;
  if (s.working_age == null || !p.system) return <p className="empty">Society and politics data is unavailable.</p>;
  const parties = [...(p.parties ?? [])].sort((a, b) => a.id.localeCompare(b.id));
  const government = parties.filter(a => p.government_ids?.includes(a.id)).map(a => a.name).join(", ");
  const elected = p.result_date !== null; const competitive = p.next_election !== null;
  const partyColor = (id: string) => colors[Number(id.split(":p").at(-1)) % colors.length];
  return <section className="country-society" aria-label="Society and Politics"><div className="country-households"><h4>Society</h4>
    <Cards values={[["Population", number(s.population ?? 0, 0)], ["Working-Age Population", number(s.working_age ?? 0, 0)], ["Employed", number(s.employed ?? 0, 0)], ["Not Employed · Working-Age Population", number(s.not_employed ?? 0, 0)], ["Non-Employment Rate", pct(s.unemployment ?? 0), "Simplified macro rate: working-age people who are not employed, without a separate participation rate."], ["Annual Birth Rate", pct(s.birth_rate ?? 0)], ["Annual Death Rate", pct(s.death_rate ?? 0)], ["Natural Growth · Annualized", s.population_growth_annualized == null ? "Not Yet Observed" : pct(s.population_growth_annualized)]]} />
    <h4>Income and Household Budget · Local Currency</h4>
    {detail.prices && <p className="price-basis">Inflation: {english(detail.prices.basis)}.{detail.prices.published && <> Published Monthly Average Index {english(number(detail.prices.published.measurement.index))} · Monthly/Initial Change {english(pct(detail.prices.published.measurement.monthly))}.</>}</p>}
    <p>One aggregated household per country. Monthly rates are planned values; actual spending accounts for shortages.</p>
    <Cards values={[["Net Income · Per Employed Person/Month", number(s.net_income ?? 0)], ["Domestic Price Index · Start = 100", number(s.price_index ?? 100)], ["Household Reserves", number(s.liquid ?? 0), s.estimated_deposits == null ? undefined : `Estimated Deposits ${number(s.estimated_deposits)} · Other Reserves ${number(s.other_reserves ?? 0)}`], ["Household Income · Monthly", number(s.monthly_income ?? 0)], ["Planned Consumption · Monthly", number(s.planned_consumption ?? 0)], ["Voluntary Savings · Monthly", number(s.planned_savings ?? 0)], ["Investment Potential · Part of Savings", number(s.investment_potential ?? 0), "Estimated allocation signal for financial markets."], ["Household Supply Fulfilment", pct(s.fulfilment ?? 0)]]} />
    {s.completed_month && <><h4>Completed Month · {english(s.completed_month.date)}</h4><Cards values={[["Actual Income", number(s.completed_month.income)], ["Actual Consumption", number(s.completed_month.consumption)], ["Actual Savings", number(s.completed_month.savings)], ["Investment Potential", number(s.completed_month.investment_potential)]]} /></>}
    </div><div className="country-politics"><h4>Politics</h4><Cards values={[["System of Government", p.system], ["Political Stability", `${number(p.stability ?? 0, 1)} / 100`, `Leadership Continuity: ${number(p.political_stability ?? 0, 1)} · Economic/Crisis Pressure: ${number(p.macro_pressure ?? 0, 1)}`], [p.system_code === "semi_presidential_democracy" ? "Cabinet" : "Current Government", government || "Executive"], ["Government Status", (p.status ?? "").replaceAll("_", " ").replace(/\b\w/g, s => s.toUpperCase())], ["Economic Policy Stance", p.economic_label ?? ""], ["Social Policy Stance", p.social_label ?? ""], ["Next Election / Leadership Review", p.next_election ? `Election · ${p.next_election}` : p.next_review ? `Leadership Review · ${p.next_review}` : "No Scheduled Leadership Cycle"], ["Executive", parties.find(a => a.id === p.executive_id)?.name ?? "Not Separate from the Government"]]} />
    <h4>{english(elected ? "Latest Simulated Election · Vote Shares" : competitive ? "Initial Mandate Allocation" : "Leadership and Continuity")}</h4>
    <p>{english(elected ? `${p.result_type?.replaceAll("_", " ")} · ${p.result_date}` : competitive ? "Initial Mandate Allocation · No Election Recorded" : "No Competitive Party Election")}</p>
    <div className="country-composition"><div>{elected ? <Composition name="Election Vote Share" values={parties.map(a => ({ name: a.name, value: a.latest_vote_share ?? 0, color: partyColor(a.id) }))} /> : <p className="empty">{english(competitive ? "No Election Recorded Yet" : "No Competitive Party Election")}</p>}</div>
      {parties.length > 0 ? <div className="table-scroll"><table><caption>Parties and Government</caption><thead><tr><th>Party</th><th>Share</th><th>Government</th></tr></thead><tbody>{parties.map(a => <tr key={a.id}><th style={{ color: partyColor(a.id) }}>{english(a.name)}</th><td>{english(competitive ? number((elected ? a.latest_vote_share ?? 0 : a.mandate_share) * 100, 1) + " %" : "No Vote Recorded")}</td><td>{p.government_ids?.includes(a.id) ? "Government" : "Opposition"}</td></tr>)}</tbody></table></div> : <p className="empty">Leadership continuity is assessed without competing party votes.</p>}
    </div>{!competitive && <p>No Competitive Party Election · Leadership Continuity</p>}</div>
  </section>;
}

function Property({ detail, charts }: {detail:CountryDetail;charts?:CountryChart[]}) {
  const p=detail.property;if(!p)return <p className="empty">Property data is unavailable.</p>;
  return <section className="country-property" aria-label="Aggregated Property Market"><h4>Property · {english(p.period)}</h4><p>Published Data {english(p.at)}. Prices and rents are in local currency per abstract unit of floor space.</p>
    <div className="property-markets">{p.markets.map((m,i)=><article key={i}><h4>{english(i===0?"Residential":"Commercial")}</h4><Cards values={[["Holdings",number(m.stock)],["Occupied Floor Space",number(m.occupied)],["Vacancy",pct(1-m.occupied/m.stock)],["Purchase Price",number(m.price)],["Rent · Monthly",number(m.rent)],["Gross Rental Yield · Vacancy Adjusted",pct(12*m.rent*m.occupied/m.stock/m.price)],["Completions · Month",number(m.completions)],["Under Construction · Already Funded",number(m.construction)]]}/></article>)}</div>
    <Cards values={[["Mortgages · Part of Existing Household Loans",number(p.mortgages)],["Loss Given Default · Mortgages",pct(p.mortgage_lgd)]]}/>
    <div className="country-chart-grid">{charts?.filter(c=>c.key.startsWith("property_")).map(c=><article key={c.key}><h4>{english(c.title)} · {english(c.unit)}</h4><HistoryChart fontFamily={BROKER_CHART_FONT} name={english(c.title)} points={c.points} color={c.color}/></article>)}</div>
  </section>;
}
function FiscalPolicy({detail}:{detail:CountryDetail}){const p=detail.fiscal_policy;if(!p)return null;return <section aria-label="Fiscal Policy"><h4>Fiscal Policy · Effective Since {english(p.effective_on)}</h4><p>Annual GDP model values; funded spending excludes interest. No additional company orders or subsidy payments.</p><Cards values={[["Effective Tax Rate",pct(p.tax)],["Government Revenue",number(p.revenue)],["Funded Government Spending",number(p.spending)],["Interest Due / Funded",`${number(p.interest_need)} / ${number(p.interest_paid)}`],["Budget Balance · Deficit Positive",number(p.deficit)],["Infrastructure",`${number(p.infrastructure,1)} / 100`],["Education",`${number(p.education,1)} / 100`],["Support Priority",p.sector??"None"],["Extraction Cost Advantage",pct(p.subsidy)]]}/><Cards values={[["General Public Services · 73%",number(p.spending*0.73)],["Infrastructure · 10%",number(p.spending*0.10)],["Education · 15%",number(p.spending*0.15)],["Industry Support · 2%",number(p.spending*0.02)]]}/>{p.pending&&<p>Approved for {english(p.pending.effective_on)}: Effective tax rate {english(pct(p.pending.tax))} · Funded Spending {english(number(p.pending.spending))}. The current settings remain in effect until then.</p>}</section>;}
function Sovereign({detail}:{detail:CountryDetail}){const s=detail.sovereign;if(!s)return <p>Sovereign finance data is unavailable.</p>;return <section aria-label="Sovereign Financing"><h4>{english(s.label)} · {english(s.last??"Opening Balance")}</h4><p>Aggregated model values; bond prices and investor principal are separate measures.</p><Cards values={[["Liquidity Buffer",number(s.buffer)],["Monthly Funding Need",number(s.need)],["Market Financing",number(s.financed)],["Buffer Drawdown",number(s.draw)],["Coverage",pct(s.coverage)],["Restructurings",String(s.episode)]]}/>{s.event&&<p>Latest Restructuring: {english(s.event.at.replace("T"," "))} UTC · 30% Haircut · Maturities +12 Months · Recovery Until {english(s.until)}</p>}</section>;}
function Banking({ detail }: { detail: CountryDetail }) {
  const b = detail.banking;
  if (!b) return <p className="empty">Banking data is unavailable.</p>;
  return <section className="country-banking" aria-label="Banks and Credit Conditions"><h4>Banks · {english(b.last_report ? `As Of ${b.last_report}` : "Opening Balance")}</h4>
    <p>Aggregated loans and deposit statistics in local currency. Access indices describe financing conditions, not actual loan approvals.</p>
    <Cards values={[["Loans · Active and in Runoff", number(b.loans)], ["Deposits · Active Bank Statistics", number(b.deposits)], ["Equity · Active Banks", number(b.equity)], ["Profit · Latest Model Period", number(b.profit)], ["Credit Conditions", `${number(b.climate * 100, 1)} / 100`], ["Households · Credit Access Index", `${number(b.household_access * 100, 1)} / 100`], ["Companies · Credit Access Index", `${number(b.corporate_access * 100, 1)} / 100`], ["Banks", String(b.banks.length)]]} />
    {b.build_up && <p>Loan book is building up · Growth is not yet comparable.</p>}
    {b.resolution&&<section aria-label="Bank Resolution"><h4>Resolution Portfolio · Current Published Data</h4><Cards values={[["Resolved Banks",String(b.resolution.count)],["Corporate Loans in Runoff",number(b.resolution.corporate_loans)],["Household Loans in Runoff",number(b.resolution.household_loans)],["Deposit Statistics in Runoff",number(b.resolution.deposits)],["Recognized Capital Shortfall",number(b.resolution.loss)]]}/>{b.resolution.last&&<p>Latest: {b.resolution.last.ticker} · {english(b.resolution.last.name)} · {english(b.resolution.last.at.replace("T"," "))} UTC</p>}<p>No new loans in the resolution portfolio; monthly runoff of 10%. Household liquidity is separate.</p></section>}
    <div className="table-scroll"><table><caption>Banks · Latest Model Period; Annual Interest Rates</caption><thead><tr><th>Bank</th><th>Status</th><th>Corporate Loans</th><th>Household Loans</th><th>Deposits</th><th>Equity</th><th>Profit</th><th>Risk Costs</th><th>Capital Ratio</th><th>Deposit Rate</th><th>Corporate Loan Rate</th><th>Household Loan Rate</th><th>Corporate/Household Interest Margin</th></tr></thead><tbody>{b.banks.map(r => <tr key={r.ticker}><th>{r.ticker}</th><td>{english(r.financial_distress?.label??"Normal Operations")}</td><td>{english(number(r.corporate_loans))}</td><td>{english(number(r.household_loans))}</td><td>{english(number(r.deposits))}</td><td className={r.equity < 0 ? "negative" : ""}>{english(number(r.equity))}</td><td className={r.profit < 0 ? "negative" : "positive"}>{english(number(r.profit))}</td><td>{english(number(r.losses))}</td><td>{english(r.capital_ratio == null ? "—" : pct(r.capital_ratio))}</td><td>{english(pct(r.deposit_rate))}</td><td>{english(pct(r.corporate_rate))}</td><td>{english(pct(r.household_rate))}</td><td>{english(pct(r.corporate_rate-r.deposit_rate))} / {english(pct(r.household_rate-r.deposit_rate))}</td></tr>)}</tbody></table></div>
  </section>;
}

function Energy({detail}:{detail:CountryDetail}){
  const e=detail.energy;if(!e)return <p className="empty">Energy data is unavailable.</p>;
  return <section className="country-energy" aria-label="Aggregated Power Supply"><h4>Energy Mix and Power Supply</h4><p>Recorded Daily Data {english(e.day??"World Start")} · Quantities in Existing Model Units.</p>
    <Cards values={[["Power Production",number(e.production)],["Power Demand",number(e.demand)],["Imports",number(e.imports)],["Exports",number(e.exports)],["Supply Coverage",pct(e.coverage)],["Import Dependency",pct(e.import_dependency)],["Power Price Index",number(e.price_index)]]}/>
    <div className="energy-composition"><Composition name="National Energy Mix" values={e.sources.map((name,i)=>({name,value:e.mix[i],color:colors[i]}))}/>
    <div className="table-scroll"><table><caption>Capacity Shares and Actual Generation</caption><thead><tr><th>Source</th><th>Share</th><th>Generation</th></tr></thead><tbody>{e.sources.map((name,i)=><tr key={name}><th>{english(name)}</th><td>{english(pct(e.mix[i]))}</td><td>{english(number(e.generation[i]))}</td></tr>)}</tbody></table></div></div>
  </section>;
}

export function CountryPanel({ world, currencies }: { world: WorldSummary; currencies: Country[] }) {
  const [overview, setOverview] = useState<MacroView>(); const [region, setRegion] = useState(""); const [tab, setTab] = useState("overview");
  const [detail, setDetail] = useState<CountryDetail>(); const [charts, setCharts] = useState<CountryChart[]>(); const [range, setRange] = useState(365);
  const [selection, setSelection] = useState<{ kind: string; code: string }>(); const [metric, setMetric] = useState<RegionalDetail>();
  const [error, setError] = useState(""); const [loading, setLoading] = useState(false);
  useEffect(() => {
    let active = true; setError("");
    if (region && overview) return;
    macroOverview(world.world_id).then(v => { if (active) setOverview(v); }).catch((e: unknown) => { if (active) setError(String(e)); });
    return () => { active = false; };
  }, [world, region]);
  useEffect(() => {
    if (!region) return; let active = true; setLoading(true); setError("");
    countryDetail(world.world_id, region).then(d => { if (active) setDetail(d); }).catch((e: unknown) => { if (active) setError(String(e)); }).finally(() => { if (active) setLoading(false); });
    return () => { active = false; };
  }, [world, region]);
  useEffect(() => {
    if (!region || !["overview","property"].includes(tab) || selection) return; let active = true;
    countryCharts(world.world_id, region, range, tab === "property").then(c => { if (active) setCharts(c); }).catch((e: unknown) => { if (active) setError(String(e)); });
    return () => { active = false; };
  }, [world, region, range, tab, selection]);
  useEffect(() => {
    if (!selection || !region) return; let active = true;
    countryMetric(world.world_id, region, selection.kind, selection.code).then(m => { if (active) setMetric(m); }).catch((e: unknown) => { if (active) setError(String(e)); });
    return () => { active = false; };
  }, [world, region, selection]);
  const [search, setSearch] = useState("");
  const currency = (name: string) => currencies.find(c => c.name === name);
  const selectedMacro = world.countries.find(c => c.name === region);
  const countries = overview?.countries.filter(c => `${c.region} ${english(c.region)} ${currency(c.region)?.code ?? ""}`.toLocaleLowerCase("en").includes(search.trim().toLocaleLowerCase("en")));
  const selectRegion = (value: string) => { if (region === value) return; setRegion(value); setTab("overview"); setSelection(undefined); setDetail(undefined); setCharts(undefined); setMetric(undefined); };
  return <section className="country-panel" data-broker-view="macro" aria-label="Countries and Macroeconomics"><header className="workspace-heading"><div><p className="eyebrow">KOCAK TERMINAL · GLOBAL ECONOMY</p><h2>{english(region || "Macro")}</h2></div><span className="market-session"><i/> {world.counts.countries} Economies · Simulation Data</span></header>{error && <p role="alert" className="notice">{english(error)}</p>}
    {!region &&
      <section className="country-directory"><header className="directory-heading"><div><h3>World Overview</h3><p>Macroeconomics, Monetary Policy and Country Risk</p></div><label className="country-search"><span>Search Country or Currency</span><input type="search" placeholder="e.g. Germany or DEM" value={search} onChange={e=>setSearch(e.target.value)}/></label></header>
      <div className="directory-meta"><span>{english(countries?.length ?? "…")} Countries</span><span>Select a country for its economy, companies and politics</span></div>
      <div className="table-scroll country-table"><table><caption>Macro Overview</caption><thead><tr>{["Country / Currency", "GDP", "Growth", "Policy Rate", "Inflation", "Non-Employment", "Central Bank Balance Sheet", "Rating"].map(h => <th key={h}>{english(h)}</th>)}</tr></thead><tbody>{countries?.map(c => <tr key={c.region}><th><button className="country-link" onClick={() => selectRegion(c.region)}><span className="country-monogram">{currency(c.region)?.code?.slice(0,2) ?? c.region.slice(0,2)}</span><span>{english(c.region)}<small>{currency(c.region)?.code ?? c.region}</small></span><span className="row-arrow">↗</span></button></th><td>{english(number(c.gdp))}</td><td className={c.growth == null ? undefined : c.growth >= 0 ? "positive" : "negative"}>{english(pct(c.growth))}{c.growth_basis && <small>{english(c.growth_basis)}</small>}</td><td>{english(pct(c.rate))}</td><td className={c.inflation >= .035 ? "negative" : undefined}>{english(pct(c.inflation))}{c.inflation_basis && <small>{english(c.inflation_basis)}</small>}</td><td>{english(pct(c.unemployment))}</td><td>{english(number(c.balance_sheet))}</td><td><span className="rating-badge">{english(c.rating)}</span></td></tr>)}{countries?.length===0 && <tr><td colSpan={8} className="holdings-empty">No country matches this search.</td></tr>}</tbody></table></div>
      </section>
    }
    {region && <><div className="settings country-navigation"><button onClick={() => selectRegion("")}>← Country Overview</button><label>Country<select value={region} onChange={e => selectRegion(e.target.value)}>{overview?.countries.map(c => <option key={c.region} value={c.region}>{english(c.region)}</option>)}</select></label><span role="status">{english(loading ? "Loading country data …" : "")}</span></div>
      {detail && <><header className="country-hero"><div className="country-identity"><span className="country-monogram large">{currency(region)?.code?.slice(0,2) ?? region.slice(0,2)}</span><div><p className="eyebrow">{english(currency(region)?.currency_name ?? "Local Currency")} · {currency(region)?.code ?? region}</p><h3>{english(detail.region)}</h3><p>{english(detail.subtitle)}</p></div></div><div className="country-hero-value"><span>Gross Domestic Product</span><strong>{english(selectedMacro ? number(selectedMacro.gdp) : "…")}</strong><span>Population {english(number(detail.population, 0))}</span></div></header>
        <div className="country-key-metrics"><Cards values={[["Rating", detail.rating, `Default Risk ${pct(detail.default_probability)}`], ["Trade Balance", number(detail.trade_balance), `Import Dependency ${pct(detail.import_dependency)}`], ["Debt / GDP", pct(detail.debt_to_gdp), "Government Debt"], ["Credit Growth", pct(detail.credit_growth), "Aggregated Loan Volume"]]} /></div>
        {selection ? <section className="country-tab-body" aria-label="Regional Indicator Details"><button onClick={() => { setSelection(undefined); setMetric(undefined); }}>Back to Country Details</button>{metric && <><h3>{english(metric.region)} | {english(metric.name)}</h3><p>{english(metric.kind === "production" ? "Regional Production and Demand" : `Trading Partners: ${metric.partners.join(", ")}`)}</p><Cards values={metric.metrics.map(m => [m.label, number(m.value), `${number(m.change)} % compared with the previous month`])} /><div className="country-chart-grid">{metric.metrics.map(m => <article key={m.label}><h4>{english(m.label)} · <span className={m.change >= 0 ? "positive" : "negative"}>{english(number(m.change))} % compared with the previous month</span></h4><HistoryChart fontFamily={BROKER_CHART_FONT} name={english(m.label)} points={m.points} color={m.color} /></article>)}</div></>}</section>
          : <><div role="tablist" aria-label="Country Details" className="finance-tabs section-tabs country-tabs">{[["overview", "Overview"], ["production", "Production"], ["trade", "Trade"], ["sectors", "Industries"], ["society", "Society and Politics"], ["banking", "Banks"], ["sovereign", "Sovereign Finances"], ["property", "Property"], ["energy", "Energy"]].map(([id, name]) => <button key={id} role="tab" aria-selected={tab === id} onClick={() => setTab(id)}>{english(name)}</button>)}</div>
            <div className="country-tab-body" data-country-tab={tab}>
            {tab === "overview" && <><div className="settings country-chart-controls" role="group" aria-label="Country history range">{[[365, "1Y"], [1825, "5Y"], [0, "ALL"]].map(([value, title]) => <button key={value} aria-pressed={range === value} onClick={() => setRange(Number(value))}>{english(title)}</button>)}</div><div className="country-chart-grid">{charts?.filter(c=>!c.key.startsWith("property_")).map(c => <article key={c.key}><h4>{english(c.title)}{english(c.unit ? ` (${c.unit})` : "")}</h4><HistoryChart fontFamily={BROKER_CHART_FONT} points={c.points} name={english(c.title)} color={c.color} /></article>)}</div></>}
            {tab === "production" && <div className="table-scroll"><table><caption>Regional Production and Demand</caption><thead><tr><th>Product</th><th>Produced</th><th>Demanded</th><th>Difference</th></tr></thead><tbody>{detail.production.map(r => <tr key={r.code}><th><button onClick={() => setSelection({ kind: "production", code: r.code })}>{english(r.name)}</button></th><td>{english(number(r.produced))}</td><td>{english(number(r.demanded))}</td><td className={r.gap >= 0 ? "positive" : "negative"}>{english(number(r.gap))}</td></tr>)}</tbody></table></div>}
            {tab === "trade" && <div className="table-scroll"><table><caption>Regional Trade</caption><thead><tr><th>Product</th><th>Exports</th><th>Imports</th><th>Net</th><th>Partner</th></tr></thead><tbody>{detail.trade.map(r => <tr key={r.code}><th><button onClick={() => setSelection({ kind: "trade", code: r.code })}>{english(r.name)}</button></th><td className="positive">{english(number(r.exports))}</td><td style={{ color: "#f59e0b" }}>{english(number(r.imports))}</td><td className={r.net >= 0 ? "positive" : "negative"}>{english(number(r.net))}</td><td>{english(r.partners.join(", "))}</td></tr>)}</tbody></table></div>}
            {tab === "sectors" && <div className="table-scroll"><table><caption>Industry Structure</caption><thead><tr><th>Industry</th><th>Focus</th><th>Capacity</th><th>Utilization</th><th>Trend</th></tr></thead><tbody>{detail.sectors.map(r => <tr key={r.sector}><th>{english(r.name)}</th><td>{english(number(r.focus))}×</td><td>{english(number(r.capacity))}</td><td className={r.utilization >= 0 ? "positive" : "negative"}>{english(pct(r.utilization))}</td><td className={r.trend >= 0 ? "positive" : "negative"}>{english(pct(r.trend))}</td></tr>)}</tbody></table></div>}
            {tab === "society" && <SocietyPolitics detail={detail} />}
            {tab === "sovereign" && <div className="country-sovereign"><Sovereign detail={detail} /><FiscalPolicy detail={detail} /></div>}
            {tab === "banking" && <Banking detail={detail} />}
            {tab === "property" && <Property detail={detail} charts={charts} />}
            {tab === "energy" && <Energy detail={detail}/>}
            </div>
          </>}
      </>}
    </>}
  </section>;
}
