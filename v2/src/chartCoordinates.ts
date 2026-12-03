// V1 FastChartView._x_values / chart_series.history_ordinal. Presentation only.
const DAY=86400000, EPOCH_ORDINAL=719163;
const months=["january","february","march","april","may","june","july","august","september","october","november","december"];
function civil(year:number,month:number,day:number):number|undefined {
  if(year<1||year>9999||month<1||month>12||day<1||day>31)return undefined;
  const d=new Date(0);d.setUTCFullYear(year,month-1,day);d.setUTCHours(0,0,0,0);
  return d.getUTCFullYear()===year&&d.getUTCMonth()===month-1&&d.getUTCDate()===day?d.getTime()/DAY+EPOCH_ORDINAL:undefined;
}
export function historyOrdinal(input:string):number|undefined {
  const value=input.trim(),prefix=value.slice(0,10);
  let m=/^(\d{4})-(\d{2})-(\d{2})$/.exec(prefix);
  if(m){const day=civil(+m[1],+m[2],+m[3]);const time=/T(\d{2}):(\d{2}):(\d{2})/.exec(value);return day===undefined?undefined:day+(time?(+time[1]*3600 + +time[2]*60 + +time[3])/86400:0); }
  m=/^(\d{4})(\d{2})(\d{2})$/.exec(prefix);if(m)return civil(+m[1],+m[2],+m[3]);
  m=/^(\d{4})(?:-W(\d{2})(?:-([1-7]))?|W(\d{2})([1-7])?)$/.exec(prefix);
  if(m){const y=+m[1],week=+(m[2]??m[4]),day=+(m[3]??m[5]??1),jan4=civil(y,1,4);if(jan4!==undefined&&week>=1&&week<=53){const start=jan4-((jan4-1)%7);const ordinal=start+(week-1)*7+day-1;const thursday=ordinal+(4-day),date=new Date((thursday-EPOCH_ORDINAL)*DAY);if(date.getUTCFullYear()===y&&ordinal>=1&&ordinal<=3652059)return ordinal;}}
  m=/^(\d{1,2})\.(\d{1,2})\.(\d{4})$/.exec(prefix);if(m)return civil(+m[3],+m[2],+m[1]);
  m=/^(?:(\d{1,2}) )?([A-Za-z]+) (\d{4})$/.exec(value);
  if(m){const month=months.findIndex(name=>name===m![2].toLowerCase()||name.slice(0,3)===m![2].toLowerCase());if(month>=0)return civil(+m[3],month+1,+(m[1]??1));}
  m=/^(\d{4})(?:-(\d{1,2}))?$/.exec(value);if(m)return civil(+m[1],+(m[2]??1),1);
  return undefined;
}
export function chartCoordinates(dates:string[]):{dateMode:boolean;x:number[]} {
  const values=dates.map(historyOrdinal);
  const valid=values.length>1&&values.every((n,i)=>n!==undefined&&(i===0||n>values[i-1]!));
  return valid?{dateMode:true,x:values as number[]}:{dateMode:false,x:dates.map((_,i)=>i)};
}
export function chartAxisLabel(value:number,dateMode:boolean):string {
  if(!dateMode)return Number.isInteger(value)?String(value):"";
  const d=new Date(Math.round((value-EPOCH_ORDINAL)*DAY/60000)*60000);
  if(Math.abs(value-Math.round(value))>1e-7)return `${String(d.getUTCDate()).padStart(2,"0")}.${String(d.getUTCMonth()+1).padStart(2,"0")} ${String(d.getUTCHours()).padStart(2,"0")}:${String(d.getUTCMinutes()).padStart(2,"0")}`;
  return `${String(d.getUTCDate()).padStart(2,"0")}.${String(d.getUTCMonth()+1).padStart(2,"0")}.${d.getUTCFullYear()}`;
}
