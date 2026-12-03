import copy from "./english-ui.json";
import catalog from "../crates/engine/data/v1-financial-display.json";
import messages from "../crates/engine/data/w85-english-messages.json";
import news from "../crates/engine/data/v1-news-display.json";

// Display strings only. Country/sector IDs, option values, tickers, requests,
// saved data and timestamps are never translated or rewritten here.
const exact=new Map<string,string>(Object.entries({...catalog.translations,...messages,...copy,...news.exact}));
const escapes=(s:string)=>s.replace(/[.*+?^${}()|[\]\\]/g,"\\$&");
const domain=Object.entries({...catalog.translations,...messages,Ortszeit:"Local Time",Zentralregierung:"Central Government",
  Vormonat:"Month-over-month",Vorjahresmonat:"Year-over-year"}).filter(([a,b])=>a!==b).sort((a,b)=>b[0].length-a[0].length);
const domainMap=new Map(domain);
const pattern=new RegExp(`(?<![\\p{L}\\p{N}_])(?:${domain.map(([s])=>escapes(s)).join("|")})(?![\\p{L}\\p{N}_])`,"gu");
const legacy = [...news.replacements] as [string,string][];
const legacyPattern=new RegExp(legacy.map(([source])=>escapes(source)).sort((a,b)=>b.length-a.length).join("|"));
export function english(value: string | null | undefined): string;
export function english(value: number): number;
export function english(value: string | number | null | undefined): string | number;
export function english(value: string | number | null | undefined): string | number {
  if(typeof value==="number")return value;
  if(value==null)return "";
  const found=exact.get(value);if(found!==undefined)return found;
  const trimmed=value.trim(),inner=exact.get(trimmed);
  if(inner!==undefined)return value.slice(0,value.indexOf(trimmed))+inner+value.slice(value.indexOf(trimmed)+trimmed.length);
  if(!/[A-Za-zÀ-ž]/.test(value))return value;
  let result=value;
  // Legacy portfolio notices use the same source as the full news reader.
  if(legacyPattern.test(result)){
    for(const [source,target]of legacy)result=source==="Inf"?result.replace(/(?<![\p{L}\p{N}_])Inf(?![\p{L}\p{N}_])/gu,target):result.split(source).join(target);
  }
  return result.replace(pattern,term=>domainMap.get(term)??term);
}
export function englishError(value: unknown): string {
  const raw=String(value),text=english(raw);
  // Keep the original rejection as Error.cause at the IPC boundary. An
  // untranslated internal diagnostic must not leak into the English UI.
  if(/[äöüßÄÖÜ]|\b(?:Ungültig\w*|Unbekannt\w*|Fehlend\w*|Fehler|Bitte|Spielstand|nicht|keine?|wurde|konnte|verfügbar|Welt|Anleihe|Aktie|Guthaben)\b/u.test(text))return "The request could not be completed. Check the input and try again.";
  return text;
}
