# Kocak Markets 2 — Portfolio case study

The design problem was to make a larger fictional economy inspectable at the pace of a trading terminal. When the simulation clock moves, company fundamentals, the price chart, the player's account and the country dashboard all need to show information that belongs to the right world and time. The step from V1 to V2 changed both the simulation and the engineering needed to maintain that agreement.

## From V1 to V2

| Area | V1 baseline | V2 change |
| --- | --- | --- |
| World generation | The historical README describes a starting world of 20 countries and 1,280 companies. | The verified RC2 Young World contained 170 countries and 6,825 companies. The latter count is an example from one generated world. The larger catalog means more company, currency and regional views for the same session. [World generation](crates/engine/src/world_start.rs) |
| Time and markets | The portfolio baseline documented day transitions. | A single UTC simulation clock supports advancing by one hour or to the next day. National sessions use the exchange's pinned offset and local opening hours. These are modeled sessions with fixed offsets. [World clock](crates/engine/src/world_clock.rs), [exchange catalog](crates/engine/data/w08-exchanges.json) |
| Economic and investment decisions | V1 already included production inputs, macroeconomic conditions, credit and portfolio accounting. | The same investigation can now begin at an intraday instrument and move across current company fundamentals, supply and country panels. Equity, FX and bond views use dedicated queries, while orders and financing go through the native session. [Company updates](crates/engine/src/company_daily.rs), [supply view](src/SupplyPanel.tsx), [financing](src/Financing.tsx) |
| Charts and the front end | The Python application provided historical instrument charts and on-demand page updates. | The TypeScript UI asks for instrument-specific windows, including hour-based ranges. A late response for a previous instrument cannot replace the selected instrument's chart, and a transient request failure can preserve the current history. [History hook](src/usePriceHistory.ts), [chart lifecycle](src/useChart.ts) |
| Persistence and verification | The historical project had continuation tests and a distinct save/load audit. | The Windows acceptance path drives the packaged React/Tauri application, generates a world, refreshes a chart, saves it and reopens the same world in a new process. [Native acceptance script](src-tauri/tests/demo_smoke.js) |

The [historical V1 case study](../docs/project_background.md) and [architecture notes](../docs/architecture.md) document the baseline. Their measurements and experiments apply to V1; this case study makes no cross-version speed claim.

## One world, several views

Start a Young World and pick a company. The stock view gives you the price and fundamentals such as revenue, cash flow and debt. The supply workspace and the country views answer different questions about the same economy. The engine has separate [company](crates/engine/src/company_daily.rs), [macro](crates/engine/src/macro_daily.rs), [regional supply](crates/engine/src/regional_supply.rs) and [event](crates/engine/src/events_daily.rs) code. The [daily coordinator](crates/engine/src/daily.rs) is the place to trace their execution. The public case study describes the delivered paths. Experimental modules and historical prototypes in the source tree do not establish user-facing capabilities.

At each clock step the engine advances the shared world; markets can be in different session states at the same UTC hour. State associated with the hour and the current day belongs to that world. When the UI advances the clock, it passes identifying information for the world and the step. The runtime can reject a stale advance rather than applying it to the wrong state. [Native commands](src-tauri/src/main.rs), [session runtime](crates/history/src/runtime.rs).

The state needed to continue the simulation differs from the data shaped for a chart or table. The history crate includes a [SQLite-backed store](crates/history/src/store.rs), a [DuckDB integration](crates/history/src/duck.rs), and [chart source selection](crates/history/src/chart_sources.rs). These boundaries let the frontend request the observations and display fields it needs without treating the rendered chart as authoritative economic state. The native runtime owns [order processing and save/load](crates/history/src/runtime.rs). The engine's [portfolio accounting](crates/engine/src/investor_accounting.rs) owns positions and related calculations.

## What was verified

In a prior RC2 acceptance run, the freshly extracted Windows package created a Young World, advanced one day and two hours, and saved at step 26. ARS/GD rendered and resized, and two refreshes kept the same chart instance. A separate process loaded the same world at step 26. This establishes the tested continuation path for that world and runtime environment. It does not establish bit-for-bit replay across platforms or all possible saved worlds.

The [fixed acceptance script](src-tauri/tests/demo_smoke.js) documents the runnable path. [Display regression checks](test-market-display.mjs) cover formatting, request errors and delayed responses across instrument changes. Broader historical lab checks had their own fixtures and environments. The [build notes](BUILD-WINDOWS.md) identify what the public snapshot can reproduce. The checks above are scoped observations, rather than a claim about performance on other machines.

## Project ownership and AI-assisted development

Özay Kocak set the product direction, translated banking and market concepts into behaviors to explore, decided what belonged in scope, exercised the application and gave concrete acceptance feedback. For example, he identified fundamentals that wrapped within numbers, an FX chart that used only part of its panel and refresh behavior that interrupted inspection. Codex supported implementation, targeted diagnostics, testing, packaging and documentation. The accepted work was reviewed against those behaviors and the evidence the checks produced.
