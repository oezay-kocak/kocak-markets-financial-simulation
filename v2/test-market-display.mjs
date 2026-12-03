import assert from "node:assert/strict";
import fs from "node:fs";
import { createRequire } from "node:module";
import ts from "typescript";

const require = createRequire(import.meta.url);
const loadSource = (path, dependencies) => {
  const code = ts.transpileModule(fs.readFileSync(new URL(path, import.meta.url), "utf8"), {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 }
  }).outputText;
  const exports = {};
  Function("exports", "require", code)(exports, key => dependencies[key] ?? require(key));
  return exports;
};
const { fundamentalValue: f, tickLabel } = loadSource("./src/format.ts", {});
assert.equal(f("Price",18.148,"money","INR"),"18.15 INR");
assert.equal(f("Revenue",128670000000,"money","INR"),"128.67B INR");
assert.equal(f("Debt",-74180000000,"money","INR"),"-74.18B INR");
assert.equal(f("Shares",15.2,"",""),"15");
assert.equal(f("Price",null,"money","INR"),"\u2014");
assert.match(f("Price",1e-12,"money","INR"),/1E-12/);
assert.match(f("Price",18.148,"money","INR","de-DE"),/18,15/);
assert.equal(new Set([1,1.000001,1.000002].map(v=>tickLabel(v,1e-6))).size,3);

// Exercise real hook effect cleanup and state transitions with controlled promise order.
const requests = [];
let state, cleanup, nextEffect;
const { usePriceHistory } = loadSource("./src/usePriceHistory.ts", {
  react: {useState: () => [state, update => {state=typeof update==="function"?update(state):update;}]},
  "./api": {financialChart: (...args) => new Promise((resolve,reject)=>requests.push({args,resolve,reject}))},
  "./display": {isRestoredWorld:()=>false,readPrepared:()=>undefined,useDisplayDemand:()=>{}},
  "./Visibility": {useVisibleEffect: fn=>{nextEffect=fn;}}
});
let world,kind,ticker;
const render=()=>usePriceHistory(world,kind,ticker,168,true,"preview");
function change(step,k,t) {
  cleanup?.();
  world={world_id:"demo",step}; kind=k; ticker=t;
  const view=render(); cleanup=nextEffect(); return view;
}
const chart=value=>({points:[{value}],candles:[]});
const drain=()=>new Promise(resolve=>setImmediate(resolve));
change(0,"Stock","A");
requests.at(-1).resolve(chart(18)); await drain();
assert.equal(render().data.points[0].value,18);
for(let step=1;step<5;step++) {
  assert.ok(change(step,"Stock","A").data);
  requests.at(-1).reject(Error("refresh interrupted")); await drain();
  assert.equal(render().data.points[0].value,18);
}
change(5,"Stock","A");
const staleStock=requests.at(-1);
assert.equal(change(6,"Forex","ARS/GLD").data,undefined);
requests.at(-1).resolve(chart(1.000002)); await drain();
staleStock.resolve(chart(999)); await drain();
assert.equal(render().data.points[0].value,1.000002);
change(7,"Forex","ARS/GLD");
const staleFx=requests.at(-1);
assert.equal(change(8,"Stock","B").data,undefined);
requests.at(-1).resolve(chart(44)); await drain();
staleFx.resolve(chart(888)); await drain();
assert.equal(render().data.points[0].value,44);
console.log("Formatting, repeated failed refreshes and out-of-order stock/FX selection checks passed.");
