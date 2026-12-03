import { english } from "./english";
import { useState, useRef } from "react";
import { useVisibleEffect as useEffect, useElementVisible } from "./Visibility";
import { financingView, type FinancingView, type InvestorOrder, type WorldSummary } from "./api";
import { money } from "./format";

type Props={world:WorldSummary;busy:boolean;onOrder:(order:InvestorOrder)=>Promise<void>;currencyCodes?:Record<string,string>};
export function Financing({world,busy,onOrder,currencyCodes={},loans=false}:Props & {loans?:boolean}) {
  const [kind,setKind]=useState("Government"),[region,setRegion]=useState(()=>world.countries[0]?.name??""),[search,setSearch]=useState("");
  const [offset,setOffset]=useState(0),[selected,setSelected]=useState(""),[years,setYears]=useState(3),[amount,setAmount]=useState(loans?5000:10000);
  const [reply,setReply]=useState<{world:WorldSummary;key:string;value:FinancingView}>(),[error,setError]=useState(""),[loading,setLoading]=useState(false);
  const host=useRef<HTMLElement>(null);const visible=useElementVisible(host);
  const key=JSON.stringify([kind,region,search,offset]);
  const view=reply?.world===world&&reply.key===key?reply.value:undefined;
  useEffect(()=>{
    let active=true;setLoading(visible);setReply(undefined);setError("");if(!visible)return;
    financingView(world.world_id,kind,region,search,offset).then(v=>{if(active)setReply({world,key,value:v});}).catch((e:unknown)=>{if(active)setError(String(e));}).finally(()=>{if(active)setLoading(false);});
    return ()=>{active=false;};
  },[world,kind,region,search,offset,visible]);
  const offer=view?.rows.find(o=>o.issuer===selected)??view?.rows[0];
  const account=view?.loans.find(l=>l.country===region);
  const valid=Number.isFinite(amount)&&amount>0&&!busy&&!loading;
  const submit=async(order:InvestorOrder)=>{setError("");try{await onOrder(order);}catch(e){setError(String(e));}};
  return <section ref={host} className="financing-ticket" aria-label={english(loans?"Borrowing and Repayment":"Bond Subscription")}>
    <header className="financing-heading"><div><p className="eyebrow">{english(loans?"FINANCING":"PRIMARY MARKET")}</p><h3>{english(loans?"Borrowing and Repayment":"Subscribe to a New Bond")}</h3></div><span className="data-badge">Local Currency Account</span></header>
    {error&&<p role="alert">{english(error)}</p>}
    <div className="settings investor-controls">
      {!loans&&<label>Issuer Type<select value={kind} disabled={busy} onChange={e=>{setKind(e.target.value);setOffset(0);setSelected("");}}><option value="Government">Government</option><option value="Corporate">Companies</option></select></label>}
      <label>Country / Currency<select value={region} disabled={busy} onChange={e=>{setRegion(e.target.value);setOffset(0);setSelected("");}}>{world.countries.map(c=><option key={c.name} value={c.name}>{english(c.name)}</option>)}</select></label>
      {!loans&&<><label>Search Issuers<input value={search} onChange={e=>{setSearch(e.target.value);setOffset(0);setSelected("");}} /></label><label>Issuer<select value={offer?.issuer??""} disabled={busy||loading} onChange={e=>setSelected(e.target.value)}>{view?.rows.map(o=><option key={o.issuer} value={o.issuer}>{english(o.issuer)} · {english(o.name)}</option>)}</select></label><label>Maturity<select value={years} disabled={busy} onChange={e=>setYears(Number(e.target.value))}>{[3,5,10].map((n,i)=><option key={n} value={n}>{n} Years · {english(money((offer?.coupons[i]??0)*100))} %</option>)}</select></label></>}
      <label>{english(loans?"Amount":"Principal")}<input type="number" min="0" step="any" disabled={busy} value={Number.isFinite(amount)?amount:""} onChange={e=>setAmount(e.target.valueAsNumber)} /></label>
      {loans?<><button disabled={!valid||!account} onClick={()=>void submit({action:"loan_borrow",country:region,amount})}>Borrow</button><button disabled={!valid||!account||account.debt<amount||account.available<amount} onClick={()=>void submit({action:"loan_repay",country:region,amount})}>Repay Loan</button></>:<button disabled={!valid||!offer||!account||account.available<amount} onClick={()=>offer&&void submit({action:"bond_subscribe",issuer_type:offer.issuer_type,issuer:offer.issuer,years,nominal:amount})}>Subscribe to Bond</button>}
    </div>
    {account&&<p>Balance: {english(money(account.available))} {english(currencyCodes[region]??region)}{english(loans?` · Debt: ${money(account.debt)} · Loan Rate: ${money(account.rate*100)} % p.a.`:" · Payment Entirely from the Local Account.")}</p>}
    {!loans&&view&&<div className="pager"><button disabled={loading||offset===0} onClick={()=>setOffset(n=>Math.max(0,n-100))}>Previous</button><span>{view.total} Issuers</span><button disabled={loading||offset+100>=view.total} onClick={()=>setOffset(n=>n+100)}>Next</button></div>}
  </section>;
}
