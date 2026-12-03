import { english, englishError } from "./english";
import { prepareNextHour, publishPreparedHour, discardPreparedHour } from "./display";
import { ShellBar } from "./ShellBar";
import { observeNativeVisibility } from "./Visibility";
import { TerminalIcon } from "./TerminalIcon";
import { RetainedPane } from "./RetainedPane";
import { InvestorPanel } from "./InvestorPanel";
import { CountryPanel } from "./CountryPanel";
import { GlobalPanel, CalendarPanel } from "./GlobalPanel";
import { SupplyPanel, TradePanel } from "./SupplyPanel";
import { NewsPanel } from "./NewsPanel";
import { useEffect, useRef, useState } from "react";
import { beginGeneration, generationStatus, cancelGeneration, type GenerationJob, saveWorld, loadWorld, investorOrder, type InvestorOrder, advanceWorld, setWorldRunning, countries, createWorld, defaultWorldConfig, worldSummary, type Country, type WorldConfig, type WorldMode, type WorldSummary } from "./api";

const modes: { mode: WorldMode; title: string; description: string }[] = [
  { mode: "GENESIS", title: "Young World", description: "Countries start from a common prosperity baseline on January 1, 1990." },
  { mode: "HETEROGENEOUS", title: "Diverse World", description: "Countries start with different levels of prosperity and industry strengths." },
  { mode: "ESTABLISHED", title: "Established World", description: "Start with 5, 10, or 25 years of aggregate market and economic history." }
];

export function App() {
  const [registry, setRegistry] = useState<Country[]>([]);
  const [config, setConfig] = useState<WorldConfig>();
  const [years, setYears] = useState(5);
  const [error, setError] = useState("");
  useEffect(() => observeNativeVisibility(setError), []);
  const worldMenu=useRef<HTMLDetailsElement>(null);
  const [overviewOpen, setOverviewOpen] = useState(false), [registryOpen, setRegistryOpen] = useState(false);
  const [world, setWorld] = useState<WorldSummary | null>(null);
  useEffect(()=>{
    // Names identify the immutable catalog entries returned by countries().
    // Reuse the startup result when loading the same catalog; a different
    // world/country set still refetches and cancels any obsolete reply.
    if(!world || registry.length===world.countries.length && world.countries.every((c,i)=>c.name===registry[i]?.name))return;
    let active=true;countries().then(rows=>{if(active)setRegistry(rows);}).catch((e:unknown)=>{if(active)setError(String(e));});return()=>{active=false;};
  },[world?.world_id,registry]);
  const [starting, setStarting] = useState(false);
  const [startError, setStartError] = useState("");
  const [dayBusy, setDayBusy] = useState(false);
  const [preparationVersion, setPreparationVersion] = useState(0);
  const [storageAction, setStorageAction] = useState("");
  const [saveMessage, setSaveMessage] = useState("");
  const [financeTab,setFinanceTab]=useState("markets");
  const [searchRequested,setSearchRequested]=useState(false);
  const openSearch=()=>{navigate("markets");setSearchRequested(true);};
  const [visited,setVisited]=useState(new Set(["finance"]));
  function acceptCreatedWorld(value:WorldSummary){setWorld(value);setVisited(new Set(["finance"]));setWorkspace("finance");setFinanceTab("markets");}
  function navigate(id:string){if(inFlight.current){queuedNavigation.current=id;return;}if(["markets","forex","bonds","portfolio"].includes(id)){setFinanceTab(id);id="finance";}setWorkspace(id);setVisited(old=>old.has(id)?old:new Set([...old,id]));}
  const [workspace, setWorkspace] = useState("finance");
  const inFlight = useRef(false);
  const latestWorld=useRef(world);latestWorld.current=world;
  const queuedDays=useRef(0),queuedNavigation=useRef<string|undefined>(undefined);
  const [pausing,setPausing]=useState(false);
  const pauseRequested=useRef(false);pauseRequested.current=pausing;
  useEffect(()=>{const key=(e:KeyboardEvent)=>{if((e.ctrlKey||e.metaKey)&&e.key.toLowerCase()==="k"&&latestWorld.current){e.preventDefault();openSearch();}};window.addEventListener("keydown",key);return()=>window.removeEventListener("keydown",key);},[]);
  useEffect(()=>{if(!searchRequested||workspace!=="finance"||financeTab!=="markets"||dayBusy)return;const frame=requestAnimationFrame(()=>{const input=[...document.querySelectorAll<HTMLInputElement>('.market-filters input[type="search"]')].find(el=>!el.closest('[hidden]'));if(input){input.focus();input.select();setSearchRequested(false);}});return()=>cancelAnimationFrame(frame);},[searchRequested,workspace,financeTab,dayBusy,world]);


  const [generation, setGeneration] = useState<GenerationJob>();
  const [cancelling, setCancelling] = useState(false);
  useEffect(() => {
    if (!generation || !["running","ready"].includes(generation.status)) return;
    let active = true; const timer = window.setTimeout(() => {
      generationStatus(generation.job_id).then(job => {
        if (!active) return; setGeneration(job);
        if (job.status === "completed" && job.world) { acceptCreatedWorld(job.world);  inFlight.current=false; setStarting(false); }
        else if (job.status === "failed" || job.status === "cancelled") { if(job.error)setStartError(englishError(job.error)); inFlight.current=false;setStarting(false); }
      }).catch((e:unknown)=>{if(active){setStartError(String(e));setGeneration(old=>old?{...old}:old);}});
    },300);return()=>{active=false;window.clearTimeout(timer);};
  },[generation]);
  async function cancelStart() {
    if (!generation || cancelling) return;setCancelling(true);
    try {const job=await cancelGeneration(generation.job_id);setGeneration(job);if(job.status==="completed"&&job.world){acceptCreatedWorld(job.world);}inFlight.current=false;setStarting(false);}
    catch(e:unknown){setStartError(String(e));}finally{setCancelling(false);}
  }
  useEffect(()=>{
    if(pausing&&!dayBusy&&!starting&&!inFlight.current&&world){if(world.running)void toggleRunning();else setPausing(false);}
  },[pausing,dayBusy,starting,world]);
  useEffect(()=>{if(!inFlight.current&&!dayBusy&&!starting&&queuedNavigation.current){const id=queuedNavigation.current;queuedNavigation.current=undefined;navigate(id);}},[dayBusy,starting,world,pausing]);
  useEffect(()=>{
    if(!world?.running||pausing){queuedDays.current=0;return;}
    if(!dayBusy&&!starting&&!inFlight.current&&queuedDays.current>0){queuedDays.current--;void progress(world,true);}
  },[world,dayBusy,starting,pausing]);
  useEffect(()=>{
    if(!world?.running || starting || storageAction || pausing) return;
    let active=true; let timer: number | undefined;
    const current=world;
    // Preparation never changes the visible world or sets global busy state.
    void prepareNextHour(current).then(hour=>{
      if(!active)return;
      timer=window.setTimeout(async()=>{
        if(!active || inFlight.current || pauseRequested.current)return;
        inFlight.current=true;setDayBusy(true);
        try {const next=await publishPreparedHour(current,hour);setWorld(next);}
        catch(e:unknown){if(active){setStartError(String(e));try{setWorld(await setWorldRunning(current,false));}catch{setWorld(await worldSummary());}}}
        finally{inFlight.current=false;setDayBusy(false);}
      },Math.max(0,hour.readyAt-performance.now()));
    }).catch(async(e:unknown)=>{
      if(!active || inFlight.current)return;setStartError(String(e));
      try{setWorld(await setWorldRunning(current,false));}catch{setWorld(await worldSummary());}
    });
    return()=>{active=false;if(timer!==undefined)window.clearTimeout(timer);void discardPreparedHour(false).catch(()=>{});};
  },[world,starting,storageAction,pausing,preparationVersion]);
  async function progress(current: WorldSummary, automatic: boolean,unit:"hour"|"day"="hour") {
    if (inFlight.current) return;
    inFlight.current = true; setDayBusy(true); setStartError(""); setSaveMessage("");
    try { setWorld(await advanceWorld(current, automatic,unit)); }
    catch (e: unknown) {
      setStartError(String(e));
      try { setWorld(await setWorldRunning(current, false)); } catch {
        try { setWorld(await worldSummary()); } catch { setWorld(previous => previous && { ...previous, running: false }); }
      }
    } finally { inFlight.current = false; setDayBusy(false); }
  }
  async function trade(order: InvestorOrder) {
    if (!world || inFlight.current) return;
    inFlight.current = true; setDayBusy(true); setStartError(""); setSaveMessage("");
    try { setWorld(await investorOrder(world.world_id, order,world.step)); }
    catch (e: unknown) { setStartError(String(e)); }
    finally { inFlight.current = false; setDayBusy(false); setPreparationVersion(v=>v+1); }
  }
  async function toggleRunning() {
    if (!world) return;
    if(inFlight.current){if(world.running){queuedDays.current=0;setPausing(true);}return;}
    inFlight.current = true; setDayBusy(true); setStartError("");
    try { setWorld(await setWorldRunning(world, !world.running)); }
    catch (e: unknown) { setStartError(String(e)); }
    finally { inFlight.current = false; setDayBusy(false); setPausing(false); }
  }
  async function persist(action: "save" | "load") {
    if (inFlight.current || (action === "save" && !world)) return;
    inFlight.current = true; setDayBusy(true); setStorageAction(action); setStartError(""); setSaveMessage("");
    try {
      if (action === "save") {
        const info = await saveWorld(world!.world_id);
        setSaveMessage(`Saved: ${info.date.split("-").reverse().join(".")} · ${String(info.hour).padStart(2,"0")}:00 UTC · ${info.path}`);
      } else {
        const loaded=await loadWorld();if(loaded.world_id!==world?.world_id)setVisited(new Set([workspace]));setWorld(loaded);
        setSaveMessage("Save loaded. The world is paused.");
      }
    } catch (e: unknown) { setStartError(String(e)); }
    finally { inFlight.current = false; setDayBusy(false); setStorageAction(""); }
  }
  useEffect(() => {
    let active = true;
    Promise.all([countries(), defaultWorldConfig(), worldSummary()]).then(([rows, initial, current]) => {
      if (active) { setRegistry(rows); setConfig(initial); setWorld(current); }
    }).catch((e: unknown) => { if (active) setError(String(e)); });
    return () => { active = false; };
  }, []);
  function chooseMode(mode: WorldMode) {
    setConfig(c => c && { ...c, mode, prehistory_years: mode === "ESTABLISHED" ? years : 0 });
  }
  async function startWorld() {
    if (!config || starting || inFlight.current || world?.running) return;
    inFlight.current=true;setStarting(true);setStartError("");setSaveMessage("");setGeneration(undefined);
    try {
      if(config.mode==="ESTABLISHED"){setGeneration(await beginGeneration(config));return;}
      acceptCreatedWorld(await createWorld(config));inFlight.current=false;setStarting(false);
    } catch(e:unknown){setStartError(String(e));inFlight.current=false;setStarting(false);}
  }
  const number = (value: number) => new Intl.NumberFormat("en-US", { maximumFractionDigits: 0 }).format(value);
  const percent = (value: number) => new Intl.NumberFormat("en-US", { style: "percent", maximumFractionDigits: 2 }).format(value);
  const worldMode = modes.find(mode=>mode.mode===(world?.mode??"GENESIS"))?.title??"World";
  return <main className={`midnight v1-terminal ${!world?"welcome-workspace":""}`}>
    <ShellBar key={world?.world_id??"empty"} world={world} busy={starting||dayBusy} allowPause={!starting&&!storageAction&&!!world?.running} pausing={pausing} onRun={()=>void toggleRunning()} onSave={()=>void persist("save")} onLoad={()=>void persist("load")} onHour={()=>world&&void progress(world,false)} onDay={()=>world&&void progress(world,false,"day")} onSearch={openSearch} navigation={null} onError={setStartError}/>
    {error && <div role="alert" className="notice">The desktop connection is unavailable. Please start the Tauri application.<details><summary>Error Details</summary>{english(error)}</details></div>}
    {saveMessage && <div role="status" className="notice app-toast"><span>{english(saveMessage)}</span><button aria-label="Dismiss Notice" onClick={()=>setSaveMessage("")}>×</button></div>}
    {startError && <p role="alert" className="notice">{english(startError)}</p>}
    {world&&<div className="workspace-status" role="status" aria-live="polite">{english(storageAction==="save"?"Saving world …":storageAction==="load"?"Loading save …":dayBusy?"Calculating time step …":"")}</div>}
    {config ? <>
      {world&&<div className="app-workspace"><nav className="side-nav" aria-label="Workspaces"><p className="nav-caption">WORKSPACES</p>{[["markets","Markets"],["forex","Forex"],["bonds","Bond Market"],["portfolio","Portfolio"],["macro","Macro"],["supply","Supply Chain"],["trade","Trade Map"],["global","Global Macro"],["news","News"]].map(([id,title])=><button key={id} aria-pressed={workspace==="finance"?financeTab===id:workspace===id} onClick={()=>navigate(id)} title={title}><TerminalIcon name={id}/><span>{title}</span></button>)}<div className="nav-footnote"><span className="data-badge">GD</span><p>Synthetic economy<br/>Live financial markets</p></div></nav>
        <div className="workspace-page">
        {[...new Set([...visited,workspace])].map(id=><RetainedPane key={`${world.world_id}:${id}`} active={workspace===id} refresh={!queuedNavigation.current} world={world}>{snapshot=>id==="finance"?<InvestorPanel currencies={registry} world={snapshot} busy={dayBusy||starting} onOrder={trade} searchRequested={searchRequested} activeTab={financeTab} onTabChange={navigate}/>:id==="macro"?<CountryPanel world={snapshot} currencies={registry}/>:id==="global"?<GlobalPanel world={snapshot}/>:id==="supply"?<SupplyPanel world={snapshot}/>:id==="trade"?<TradePanel world={snapshot}/>:id==="news"?<NewsPanel world={snapshot}/>:<CalendarPanel world={snapshot}/>}</RetainedPane>)}
        </div></div>}
      <details ref={worldMenu} className="world-menu" open={!world||undefined} onToggle={event=>{if(event.target===event.currentTarget&&!event.currentTarget.open){event.currentTarget.querySelectorAll<HTMLDetailsElement>("details[open]").forEach(d=>d.open=false);setOverviewOpen(false);setRegistryOpen(false);}}} onKeyDown={event=>{if(event.key!=="Escape")return;event.preventDefault();event.stopPropagation();const children=event.currentTarget.querySelectorAll<HTMLDetailsElement>("details[open]");const target=children.length?children[children.length-1]:event.currentTarget;target.open=false;target.querySelector<HTMLElement>("summary")?.focus();}}><summary aria-label="World & Settings" title="World & Settings"><TerminalIcon name="global"/><span>World &amp; Settings</span></summary><div className="world-menu-content"><div className="world-tools"><details className="start-settings" open={!world||undefined}><summary>New Simulation</summary>
    <header className="world-tool-heading"><h1>Create a world</h1></header>

      <fieldset className="modes" disabled={starting}><legend>World Mode</legend>{modes.map(({ mode, title, description }) => <label className={`mode ${config.mode === mode ? "selected" : ""}`} key={mode}>
        <input type="radio" name="mode" value={mode} checked={config.mode === mode} onChange={() => chooseMode(mode)} />
        <strong>{english(title)}</strong><p>{english(description)}</p>
      </label>)}</fieldset>
      <section className="settings world-start-controls">
        <label>Seed<input type="number" min={0} max={2147483647} step={1} required disabled={starting} value={config.seed} onChange={e => {
          const seed = e.currentTarget.valueAsNumber;
          if (Number.isInteger(seed) && seed >= 0 && seed <= 2147483647) setConfig({ ...config, seed });
        }} /></label>
        <label>Prehistory<select value={config.mode === "ESTABLISHED" ? years : ""} disabled={starting || config.mode !== "ESTABLISHED"} onChange={e => {
          const value = Number(e.target.value); setYears(value); setConfig({ ...config, prehistory_years: value });
        }}><option value="" disabled>No Prehistory</option>{[5,10,25].map(y => <option key={y} value={y}>{y} Years</option>)}</select></label>
        <button disabled={starting || dayBusy || world?.running} onClick={() => void startWorld()}>{english(starting ? "Creating world …" : "Create World")}</button>
      </section>
      {starting && generation && <section className="world-generation" aria-label="World Generation"><h2>Established World · {config.prehistory_years} Years</h2><p role="status">{english(({initialization:"Creating initial world",coarse_history:"Annual and monthly prehistory",daily_burn_in:"Daily transition period",compaction:"Compacting history",validation:"Validating world",checkpoint:"Saving initial state",completed:"World ready"} as Record<string,string>)[generation.progress?.stage??""]??"Preparing generation")}</p><progress max={100} value={generation.progress?.percent??0}/><p>{english(generation.progress?.simulation_date)} · {generation.progress?.completed??0} / {generation.progress?.total??0} · Elapsed {Math.round(generation.progress?.elapsed_seconds??0)} s{english(generation.progress?.eta_seconds!=null?` · Estimated Remaining ${Math.round(generation.progress.eta_seconds)} s`:"")}</p><button disabled={cancelling} onClick={()=>void cancelStart()}>{english(cancelling?"Cancelling …":"Cancel Generation")}</button></section>}
      {generation?.status==="cancelled" && <p role="status" className="notice">Generation cancelled. The existing world is preserved.</p>}
      </details>
      {world && <details className="world-overview" onToggle={event=>setOverviewOpen(event.currentTarget.open)}><summary>World Overview</summary>{overviewOpen && <section className="world-overview-body" aria-label="Created World" aria-live="polite">
        <header className="world-tool-heading">
          <div><h2>{english(world.name||worldMode)}</h2>
            <p>{world.name&&`${worldMode} · `}Seed {world.seed} · {number(world.total_population)} Residents · {number(world.player_cash_gd)} GD Cash</p>
          </div>
          <time dateTime={world.date}>{world.date.split("-").reverse().join(".")}</time>
        </header>
        <div className="world-counts">{([
          ["Countries", world.counts.countries], ["Companies", world.counts.companies], ["Commodities", world.counts.commodities],
          ["Products & Services", world.counts.products], ["Crypto Networks", world.counts.cryptos], ["Indices", world.counts.indices],
          ["Bonds", world.counts.bonds], ["Funds & ETFs", world.counts.funds], ["Derivatives", world.counts.derivatives]
        ] as [string, number][]).map(([label, value]) => <article key={label}><strong>{english(number(value))}</strong><span>{english(label)}</span></article>)}</div>
        <header className="panel-title"><h3>Country Data</h3></header>
        <div className="table-scroll terminal-data-table"><table><caption className="sr-only">Current Country Data</caption><thead><tr><th scope="col">Country</th><th scope="col">Population</th><th scope="col">Inflation</th><th scope="col">Non-Employment</th><th scope="col">Labor Force</th><th scope="col">Leading Industry</th></tr></thead>
          <tbody>{world.countries.map(country => <tr key={country.name}><th scope="row">{english(country.name)}</th><td>{number(country.population)}</td><td>{percent(country.inflation)}</td><td>{percent(country.unemployment)}</td><td>{number(country.labor_force)}</td><td>{english(country.main_sector)}</td></tr>)}</tbody></table></div>
        <p className="world-save-note">Saving replaces the current save. Loading discards unsaved changes. Keep the save file and history directory together.</p>
      </section>}</details>}</div>
      <details className="country-registry" onToggle={event=>setRegistryOpen(event.currentTarget.open)}><summary>Countries and Currencies · {registry.length}</summary>
      {registryOpen && <section className="world-currency-body"><header className="world-tool-heading"><h2>Currency Directory</h2><p>Reserve Currency · GD</p></header><div className="registry">{registry.map(country => <article key={country.code}><strong>{english(country.name)}</strong><span>{english(country.currency_name)} · {country.code} · {country.symbol}</span></article>)}</div></section>}</details></div></details>
    </> : !error && <p role="status">Connecting to desktop …</p>}
    <footer>KOCAK MARKETS <span>A synthetic world. Your perspective on the markets.</span></footer>
  </main>;
}
