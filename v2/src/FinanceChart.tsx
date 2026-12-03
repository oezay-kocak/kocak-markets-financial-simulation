import { tickLabel } from "./format";
import { english } from "./english";
import { useEffect, useMemo, useState } from "react";
import { useChart } from "./useChart";
import { chartCoordinates, chartAxisLabel } from "./chartCoordinates";
import * as echarts from "echarts/core";
import { LineChart, CandlestickChart, BarChart } from "echarts/charts";
import { GridComponent, TooltipComponent, LegendComponent, DataZoomComponent, AxisPointerComponent, MarkLineComponent } from "echarts/components";
import { CanvasRenderer } from "echarts/renderers";
import type { FinanceChart as ChartData } from "./api";

echarts.use([LineChart, CandlestickChart, BarChart, GridComponent, TooltipComponent, LegendComponent, DataZoomComponent, AxisPointerComponent, MarkLineComponent, CanvasRenderer]);
export const BROKER_CHART_FONT = "Inter, Segoe UI, sans-serif";

// Render only: candles, indicators and returns are supplied by Rust.
export function FinanceChart({ data, mode, indicators, name, zoomKey, priceDigits, fontFamily = "Segoe UI, sans-serif", showNavigator = true, pending = false, emptyLabel = "History develops as the simulation runs." }: { data?: ChartData; mode: string; indicators: number[]; name: string; zoomKey?: string; priceDigits?: number; fontFamily?: string; showNavigator?: boolean; pending?: boolean; emptyLabel?: string }) {
  const [zoomed, setZoomed] = useState(false);
  const [zoomReset, setZoomReset] = useState(0);
  const identity = zoomKey ?? `${name}:${mode}:${data?.points[0]?.date}:${data?.points.length}`;
  useEffect(() => { setZoomed(false); }, [identity]);
  const indicatorKey = indicators.join(",");
  const option = useMemo<echarts.EChartsCoreOption | undefined>(() => {
    if (!data?.points.length) return undefined;
    const candle = mode === "Candle" && data.candles.length > 0;
    const points = candle ? data.candles : data.points;
    const coordinates=chartCoordinates(points.map(p=>p.date));
    const candleDate = candle && points.length === 1 ? points[0].date : undefined;
    const colors = ["#c2d1eb", "#d6b379", "#a99bd5"];
    const number = (value: number) => value.toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: priceDigits ?? 4 });
    const date = (value: string) => /^\d{4}-\d{2}-\d{2}$/.test(value) ? value.split("-").reverse().join(".") : value;
    const axisLabel = (value: number) => candleDate ? (value === 0 ? date(candleDate) : "") : chartAxisLabel(value,coordinates.dateMode);
    const tooltip = (params: unknown) => {
      const index = ((Array.isArray(params) ? params[0] : params) as { dataIndex?: number } | undefined)?.dataIndex;
      const point = index === undefined ? undefined : points[index];
      if (!point || index === undefined) return "";
      const lines = candle ? [`Open  ${number(point.open)}`, `High  ${number(point.high)}`, `Low  ${number(point.low)}`, `Close  ${number(point.close)}`] : [`${name}  ${number(point.value)}`];
      for (const period of indicators) { const value = (candle ? data.candle_ema : data.ema)[String(period)]?.[index]; if (value !== undefined) lines.push(`EMA ${period}  ${number(value)}`); }
      return [date(point.date), ...lines].join("\n");
    };
    const latest=points[points.length-1];
    const marker={silent:true,symbol:"none",lineStyle:{color:"#6597ff",type:"dashed" as const,opacity:0.55},label:{show:true,position:"end" as const,color:"#f4f8ff",backgroundColor:"#376fce",padding:[3,5],borderRadius:3,fontSize:10,formatter:()=>number(candle?latest.close:latest.value)},data:[{yAxis:candle?latest.close:latest.value}]};
    return { animation: false, textStyle: { fontFamily }, legend: { show:indicators.length>0, top: 0, textStyle: { color: "#a7b4c6", fontSize: 11 }, icon: "roundRect", itemHeight: 3 }, grid: { left: 8, right: 70, top: indicators.length?28:12, bottom: showNavigator ? 48 : 29 }, tooltip: { trigger: "axis", confine: true, formatter: tooltip, renderMode: "richText", backgroundColor: "#111d2e", borderColor: "#344b6c", textStyle: { color: "#e8edf5", fontSize: 12, lineHeight: 20 }, axisPointer: { type: "cross", snap: true, lineStyle: { color: "#7286a2", type: "dashed" }, crossStyle: { color: "#7286a2" }, label: { backgroundColor: "#2c405e" } } },
      dataZoom: [{ id: "price-inside", type: "inside", xAxisIndex: 0, start: 0, end: 100 }, { id: "price-slider", type: "slider", show: showNavigator, xAxisIndex: 0, bottom: 3, height: 19, borderColor: "#283649", backgroundColor: "#101a29", fillerColor: "rgba(75,139,245,.18)", handleStyle: { color: "#7e9ecb", borderColor: "#7e9ecb" }, dataBackground: { lineStyle: { color: "#58718f" }, areaStyle: { color: "#192c46" } }, textStyle: { color: "#8fa0b8" }, start: 0, end: 100 }],
      xAxis: { type: "value",splitNumber:4, splitLine:{show:false}, axisLine:{lineStyle:{color:"#2a3c55"}}, axisTick:{show:false}, scale:true, boundaryGap:["2%","2%"], axisPointer:{label:{formatter:(p:{value:number})=>axisLabel(p.value)}}, axisLabel: { color: "#a7b8d1", fontSize: 12, hideOverlap: true, formatter: axisLabel } },
      yAxis: { type: "value", position:"right", scale: true, axisLabel: { color: "#9aadcb", fontSize: 11, formatter:(v:number)=>v.toLocaleString("en-US",{maximumFractionDigits:priceDigits ?? 2,notation:Math.abs(v)>=1_000_000?"compact":"standard"}) }, splitLine: { lineStyle: { color: "#212c3a", type: "solid" } } },
      series: [candle ? { id: "price", name, type: "candlestick", barMaxWidth: 18, markLine:marker, layout:"horizontal", dimensions:["date","open","close","low","high"], encode:{x:0,y:[1,2,3,4]}, data: points.map((p,i) => [coordinates.x[i],p.open, p.close, p.low, p.high]), itemStyle: { color: "#8de8c1", color0: "#ff938a", borderColor: "#b1f7d8", borderColor0: "#ffaca4", borderWidth: 1.5 } } : { id: "price", name, type: "line", markLine:marker, showSymbol: points.length===1,symbolSize:5, data: points.map((p,i) => [coordinates.x[i],p.value]), lineStyle: { color: "#6597ff", width: 2 }, areaStyle: { color: new echarts.graphic.LinearGradient(0, 0, 0, 1, [{ offset: 0, color: "rgba(101,151,255,.10)" }, { offset: 1, color: "rgba(101,151,255,0)" }]) } },
        ...indicators.map(period => ({ id: `ema-${period}`, name: `EMA ${period}`, type: "line", showSymbol: false, data: ((candle ? data.candle_ema : data.ema)[String(period)]??[]).map((v,i)=>[coordinates.x[i],v]), lineStyle: { color: colors[[20, 50, 200].indexOf(period)] } }))] };
  }, [data, mode, indicatorKey, name, priceDigits, fontFamily, showNavigator]);
  const element = useChart(option, `${identity}:${zoomReset}`, () => setZoomed(true), `midnight-price-v4:${name}:${mode}:${indicatorKey}:${priceDigits}:${fontFamily}:${showNavigator}`);
  return <div className="history-chart" role="img" aria-label={english(name)} aria-busy={pending || undefined}><div ref={element} className="chart-canvas" />{zoomed && <button className="chart-reset" onClick={() => { setZoomReset(n => n + 1); setZoomed(false); }}>Reset Zoom</button>}{data?.points.length===1&&<span className="chart-observation-note">{data.interval==="Aggregate history" ? "One modelled observation" : "One recorded observation"}</span>}{!data?.points.length && <p className="empty">{pending ? "Loading price history…" : emptyLabel}</p>}</div>;
}

export function PreviewChart({ data, name, pending = false, detailed = false, fontFamily = "Segoe UI, sans-serif" }: {
  data?: ChartData; name: string; pending?: boolean; detailed?: boolean; fontFamily?: string;
}) {
  const option = useMemo<echarts.EChartsCoreOption | undefined>(() => {
    if (!data?.points.length) return undefined;
    const coordinates = chartCoordinates(data.points.map(p => p.date));
    const values = data.points.map(point => point.value);
    const low = values.reduce((a,b) => Math.min(a,b), Infinity), high = values.reduce((a,b) => Math.max(a,b), -Infinity);
    const padding = high > low ? (high-low)*0.06 : Math.max(Math.abs(low)*0.0001, 1e-8);
    const axisMin = low-padding, axisMax = high+padding;
    return {
      animation: false,
      textStyle: { fontFamily },
      grid: detailed ? { left: 8, right: 8, top: 12, bottom: 4, containLabel: true } : { left: 2, right: 2, top: 8, bottom: 8 },
      tooltip: {
        trigger: "axis", confine: true, renderMode: "richText",
        axisPointer: { type: "line", lineStyle: { color: "#7286a2", type: "dashed" } },
        formatter: (params: unknown) => {
          const item = (Array.isArray(params) ? params[0] : params) as { dataIndex?: number };
          const point = data.points[item?.dataIndex ?? 0];
          return point ? `${point.date}\n${name}  ${point.value.toLocaleString("en-US")}` : "";
        },
        textStyle: { color: "#e8edf5" }, backgroundColor: "#111d2e", borderColor: "#344b6c",
      },
      xAxis: {
        type: "value", show: detailed, scale: true, splitNumber: 4, boundaryGap: ["1%", "1%"],
        splitLine: { show: false }, axisTick: { show: false },
        axisLine: { lineStyle: { color: "#2a3c55" } },
        axisLabel: { color: "#9aadcb", fontSize: 11, hideOverlap: true,
          formatter: (value: number) => chartAxisLabel(value, coordinates.dateMode) },
      },
      yAxis: {
        type: "value", show: detailed, scale: true, position: "right", min: axisMin, max: axisMax, splitNumber: 4,
        axisLabel: { color: "#9aadcb", fontSize: 11,
          formatter: (value: number) => tickLabel(value, (axisMax-axisMin)/8) },
        splitLine: { lineStyle: { color: "#222e3d" } },
      },
      series: [{
        id: "preview-price", name, type: "line", showSymbol: data.points.length === 1, symbolSize: 5,
        data: data.points.map((p, i) => [coordinates.x[i], p.value]),
        lineStyle: { color: "#76a6ff", width: detailed ? 2 : 1.5 },
        areaStyle: { color: new echarts.graphic.LinearGradient(0, 0, 0, 1, [
          { offset: 0, color: "rgba(81,146,249,.15)" }, { offset: 1, color: "rgba(81,146,249,0)" },
        ]) },
      }],
    };
  }, [data, name, detailed, fontFamily]);
  const element = useChart(option, undefined, undefined, `midnight-preview-v3:${name}:${detailed}:${fontFamily}`);
  return <div className="preview-chart" role="img" aria-label={english(name)}><div ref={element} className="chart-canvas" />{data?.points.length===1&&<span className="chart-observation-note">One recorded observation</span>}{!data?.points.length && <span className="preview-placeholder">{pending ? "Loading price history…" : "No recorded price movement yet."}</span>}</div>;
}

export function ExposureChart({ values, name, fontFamily = "Segoe UI, sans-serif" }: { values: { name: string; value: number }[]; name: string; fontFamily?: string }) {
  const option = useMemo<echarts.EChartsCoreOption | undefined>(() => values.length ? ({ animation: false, textStyle: { fontFamily }, tooltip: { trigger: "axis", renderMode: "richText" }, grid: { left: 12, right: 18, top: 18, bottom: 15, containLabel: true }, xAxis: { type: "category", data: values.map(v => v.name), axisLabel: { color: "#839abb", fontSize: 10, rotate: values.length > 6 ? 20 : 0 } }, yAxis: { type: "value", position: "right", axisLabel: { color: "#7389a8", fontSize: 10 }, splitLine: { lineStyle: { color: "#26344a", type: "dashed", opacity: .6 } } }, series: [{ name, type: "bar", barMaxWidth: 48, data: values.map(v => v.value), itemStyle: { color: "#6597ff", borderRadius: [3, 3, 0, 0] } }] }) : undefined, [values, name, fontFamily]);
  const element = useChart(option);
  return <div className="history-chart" role="img" aria-label={english(name)}><div ref={element} className="chart-canvas" />{values.length === 0 && <p className="empty">No exposure yet.</p>}</div>;
}

export function PositioningChart({ long, short, longShare, shortShare }: { long: number; short: number; longShare: number; shortShare: number }) {
  const option = useMemo<echarts.EChartsCoreOption>(() => ({ animation: false, tooltip: { trigger: "axis" }, grid: { left: 55, right: 65, top: 10, bottom: 30 }, xAxis: { type: "value", axisLabel: { color: "#a7b4c6" } }, yAxis: { type: "category", inverse: true, data: ["Long", "Short"], axisLabel: { color: "#a7b4c6" } }, series: [{ type: "bar", data: [{ value: long, itemStyle: { color: "#14b8a6" }, label: { show: true, position: "right", formatter: `${longShare.toFixed(1)}%`, color: "#c9d7e6" } }, { value: short, itemStyle: { color: "#f43f5e" }, label: { show: true, position: "right", formatter: `${shortShare.toFixed(1)}%`, color: "#c9d7e6" } }] }] }), [long, short, longShare, shortShare]);
  const element = useChart(option);
  return <div style={{ height: 150 }} ref={element} role="img" aria-label="Long and Short Open Interest" />;
}
