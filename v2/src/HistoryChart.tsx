import { english } from "./english";
import { useMemo } from "react";
import { useChart } from "./useChart";
import { chartCoordinates, chartAxisLabel } from "./chartCoordinates";
import * as echarts from "echarts/core";
import { LineChart } from "echarts/charts";
import { GridComponent, TooltipComponent } from "echarts/components";
import { CanvasRenderer } from "echarts/renderers";

echarts.use([LineChart, GridComponent, TooltipComponent, CanvasRenderer]);

export interface ChartPoint { date: string; value: number }

// Presentation only. Values come from Rust/history queries, never a UI simulation.
export function HistoryChart({ points, name, color = "#6597ff", fontFamily = "Segoe UI, sans-serif" }: {
  points: ChartPoint[]; name: string; color?: string; fontFamily?: string;
}) {
  const option = useMemo<echarts.EChartsCoreOption | undefined>(() => { if(!points.length)return undefined;const coordinates=chartCoordinates(points.map(p=>p.date));return ({
      animation: false,
      textStyle: { fontFamily },
      grid: { left: 12, right: 16, top: 16, bottom: 12, containLabel: true },
      tooltip: { trigger: "axis", formatter:(params:unknown)=>{const item=(Array.isArray(params)?params[0]:params) as {dataIndex?:number};const p=points[item?.dataIndex??0];return p?`${p.date}\n${name}  ${p.value.toLocaleString("en-US")}`:"";}, confine:true,backgroundColor:"#182231",borderColor:"#344257",textStyle:{color:"#e8edf5",fontSize:12,lineHeight:20},renderMode:"richText" },
      xAxis: coordinates.dateMode ? {type:"value",scale:true,splitNumber:3,splitLine:{show:false},axisLine:{lineStyle:{color:"#2a3b51"}},axisLabel:{color:"#a1aec0",fontSize:11,hideOverlap:true,formatter:(n:number)=>chartAxisLabel(n,true)}} : { type: "category", data: points.map(p => p.date), axisLine:{lineStyle:{color:"#2a3b51"}}, axisLabel: { color: "#a1aec0", fontSize:11,hideOverlap:true } },
      yAxis: { type: "value", position: "right", scale: true,splitNumber:4, axisLabel: { color: "#a1aec0", fontSize: 11 }, splitLine: { lineStyle: { color: "#263140", type: "solid", opacity: .72 } } },
      series: [{ name, type: "line", showSymbol: points.length === 1, symbolSize: 5, itemStyle: { color }, data: coordinates.dateMode?points.map((p,i)=>[coordinates.x[i],p.value]):points.map(p=>p.value), lineStyle: { color, width: 2 }, areaStyle: { color: new echarts.graphic.LinearGradient(0, 0, 0, 1, [{ offset: 0, color }, { offset: 1, color: "transparent" }]), opacity: .05 } }]
    }); }, [points, name, color, fontFamily]);
  const element = useChart(option);
  // ECharts owns only the inner canvas host. Its disposal must never remove
  // React's empty-state node during an asynchronous history refresh.
  return <div className="history-chart" role="img" aria-label={english(name)}>
    <div ref={element} className="chart-canvas" />
    {points.length === 1 && <span className="chart-observation-note">One recorded observation</span>}
    {points.length === 0 && <p className="empty">No world history yet.</p>}
  </div>;
}
