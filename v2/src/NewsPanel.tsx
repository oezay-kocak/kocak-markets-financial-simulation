import { english } from "./english";
import { RetainedPane } from "./RetainedPane";
import { useVisibleEffect as useEffect } from "./Visibility";
import { useMemo, useRef, useState } from "react";
import { newsView, type NewsView, type WorldSummary } from "./api";
import { CalendarPanel } from "./GlobalPanel";

const categories:Record<string,string>={"All Categories":"All Categories","Central Bank":"Central Bank","Macro":"Macroeconomics","Positive":"Positive","Negative":"Negative","Neutral":"Neutral"};
const priorities:Record<string,string>={"All Priorities":"All Priorities",Critical:"Critical",High:"High",Medium:"Medium",Normal:"Normal"};
const categoryLabel=(value:string)=>categories[value]??value;
const priorityLabel=(value:string)=>priorities[value]??value;

// Classification, filtering, display text and ordering stay in the Rust reader.
export function NewsPanel({world}:{world:WorldSummary}) {
  const [data,setData]=useState<NewsView>();const [query,setQuery]=useState("");const [category,setCategory]=useState("All Categories");const [priority,setPriority]=useState("All Priorities");const [selection,setSelection]=useState("");const [tab,setTab]=useState("calendar");const [error,setError]=useState("");const [loading,setLoading]=useState(false);
  const article=useRef<HTMLElement>(null);
  useEffect(()=>{
    if(tab!=="market")return;
    let active=true;setError("");setLoading(true);
    newsView(world.world_id,query,category,priority).then(v=>{
      if(!active)return;setData(v);if(v.category!==category)setCategory(v.category);
      setSelection(old=>v.rows.some(r=>r.date+"\0"+r.headline===old)?old:v.rows[0]?v.rows[0].date+"\0"+v.rows[0].headline:"");
    }).catch((e:unknown)=>{if(active)setError(String(e));}).finally(()=>{if(active)setLoading(false);});
    return()=>{active=false;};
  },[world,tab,query,category,priority]);
  const visible=useMemo(()=>new Set(data?.visible??[]),[data]);
  const selected=data?.rows.find(r=>r.date+"\0"+r.headline===selection);
  const selectedVisible=selected&&data&&visible.has(data.rows.indexOf(selected));
  const reset=()=>{setQuery("");setCategory("All Categories");setPriority("All Priorities");};
  const choose=(key:string)=>{setSelection(key);if(window.matchMedia("(max-width:900px)").matches)article.current?.scrollIntoView({block:"start"});};
  return <section className="news-panel news-workspace" aria-label="News and Events" data-broker-view="news">
    <header className="workspace-heading"><h2>{tab==="calendar"?"Economic Calendar":"Market News"}</h2><span className="market-session"><i/> {english(world.date)} UTC</span></header>
    <div className="finance-tabs section-tabs" role="tablist" aria-label="News Sections"><button id="news-calendar-tab" role="tab" aria-selected={tab==="calendar"} aria-controls="news-calendar" onClick={()=>setTab("calendar")}>Economic Calendar</button><button id="news-market-tab" role="tab" aria-selected={tab==="market"} aria-controls="news-market" onClick={()=>setTab("market")}>Market News</button></div>
    <div id="news-calendar" role="tabpanel" aria-labelledby="news-calendar-tab" hidden={tab!=="calendar"}><RetainedPane active={tab==="calendar"} world={world}>{snapshot=><CalendarPanel world={snapshot} embedded/>}</RetainedPane></div>
    <div id="news-market" role="tabpanel" aria-labelledby="news-market-tab" hidden={tab!=="market"}>
      {error&&<p role="alert" className="notice">{english(error)}</p>}
      <div className="news-toolbar"><label>Search<input type="search" aria-label="Search News" placeholder="Story, Topic or Date" value={query} onChange={e=>setQuery(e.target.value)}/></label><label>Category<select aria-label="News Category" value={category} onChange={e=>setCategory(e.target.value)}>{(data?.categories??["All Categories"]).map(c=><option key={c} value={c}>{english(categoryLabel(c))}</option>)}</select></label><label>Priority<select aria-label="News Priority" value={priority} onChange={e=>setPriority(e.target.value)}>{["All Priorities","Critical","High","Medium","Normal"].map(p=><option key={p} value={p}>{english(priorityLabel(p))}</option>)}</select></label>{(query||category!=="All Categories"||priority!=="All Priorities")&&<button className="filter-reset" onClick={reset}>Reset</button>}</div>
      <div className="news-content"><section className="news-feed-pane" aria-label="Market News" aria-busy={loading}><header className="panel-title"><h3>Stories</h3><span role="status">{english(loading?"Loading …":`${data?.visible.length??0} Matches`)}</span></header><div className="news-feed">
        <table className="news-table">
          <caption className="sr-only">Market News</caption>
          <colgroup><col className="news-col-story"/><col className="news-col-priority"/><col/></colgroup>
          <thead><tr><th scope="col">Story</th><th scope="col">Priority</th><th scope="col">Impact</th></tr></thead>
          <tbody>
            {data?.rows.map((r,i)=>{
              const key=r.date+"\0"+r.headline;
              const headline=english(r.display_headline);
              return <tr key={`${key}:${i}`} hidden={!visible.has(i)} aria-selected={key===selection} onClick={()=>choose(key)} data-news={i} data-news-row={i}>
                <th scope="row">
                  <button className="news-row-button" title={headline}>{headline}</button>
                  <small className="news-story-meta">{english(r.date)} · {english(r.display_topic)}</small>
                </th>
                <td><span className="priority-badge" data-priority={r.priority}>{english(priorityLabel(r.priority))}</span></td>
                <td>{english(r.impact)}</td>
              </tr>;
            })}
            {!loading&&data&&!data.visible.length&&<tr><td colSpan={3} className="holdings-empty">{data.rows.length?"No matching stories. Adjust the filters.":"No stories yet. Events and reports appear as the simulation develops."}</td></tr>}
          </tbody>
        </table>
      </div></section>
      <article ref={article} className="news-detail" aria-label="Story Details" data-selected-news={selected&&data?data.rows.indexOf(selected):undefined}>{selected?<><header className="news-article-meta"><span>{english(selected.display_topic)}</span><span className="priority-badge" data-priority={selected.priority}>{english(priorityLabel(selected.priority))}</span><time>{english(selected.date)}</time></header><h3>{english(selected.display_headline)}</h3><dl className="news-article-facts"><div><dt>Category</dt><dd>{english(categoryLabel(selected.category))}</dd></div><div><dt>Market Impact</dt><dd>{english(selected.impact)}</dd></div>{selected.tag&&<div><dt>Tag</dt><dd>{english(selected.tag)}</dd></div>}</dl>{!selectedVisible&&<p className="release-basis">The selected story is outside the current filter.</p>}<div className="news-article-body">{english(selected.display_body)}</div></>:<div className="news-article-empty"><h3>Select a story</h3><p>Its full text and market impact appear here.</p></div>}</article>
    </div></div>
  </section>;
}
