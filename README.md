# Kocak Markets 2

Kocak Markets 2 is a Windows desktop simulation of a fictional economy and its financial markets. It uses Rust, Tauri, and React with TypeScript. Explore company fundamentals, track simulated prices, and manage a portfolio as the economy evolves.

[V2 overview](v2/README.md) · [V2 portfolio case study](v2/CASE-STUDY.md) · [RC2 release notes](v2/RELEASE-NOTES.md) · [Windows build instructions](v2/BUILD-WINDOWS.md)

### Kocak Markets 2 screenshots

Captured in hidden WebView2 test runs using fresh synthetic Young Worlds. The Stocks and Forex images show the updated overview charts. Select an image to open it at full size.

[![Stocks workspace with a simulated equity list and selected quote and chart](v2/screenshots/equity.png)](v2/screenshots/equity.png)

**Stocks.** Compare simulated equity quotes alongside the selected company's full-height chart, market cap and rating.

[![FX workspace filtered to ARS and GD with the ARS/GD hourly price chart](v2/screenshots/fx.png)](v2/screenshots/fx.png)

**Forex.** ARS/GD shows hourly simulated prices in a permanent chart pane after advancing the world.

[![Macro world overview showing simulated GDP, policy rates and inflation assumptions](v2/screenshots/macro.png)](v2/screenshots/macro.png)

**Macro.** Compare country indicators. At this early stage the view identifies values based on opening assumptions.


### What V2 adds

- **A larger generated economy.** One verified Young World had 170 countries and 6,825 companies. The company count depends on the generated world.
- **Hourly market sessions.** A shared UTC clock advances one hour at a time or to the next day. National markets apply their own modeled opening hours using fixed exchange offsets.
- **Several views of one economy.** Compare a company's revenue, cash flow and debt with its price history, then follow production and supply in the supply workspace and country indicators in the macro views.
- **History across refresh and save/load.** Charts track the selected instrument as the world advances. In the RC2 check, ARS/GD survived two hourly refreshes and a new process loaded the saved world at step 26.


The V2 application code is proprietary and available for inspection. Third-party components retain their own terms. The historical [V1 Python edition](https://github.com/oezay-kocak/kocak-markets-financial-simulation/tree/b3d58e4478c3ece5121f86a86aee3d51eb5f5c80) described below is covered by the [V1 MIT License](LICENSE).

## Kocak Markets V1 — Historical Python edition

_The screenshots in this section show the historical V1 Python application._

**Financial & Economic Simulation | AI-Assisted Development**

A Python desktop simulation connecting macroeconomics, company fundamentals, production chains and financial markets in a fictional economy. Explore those relationships through an interactive terminal and manage a trading portfolio within the simulated world.

**A portfolio project by Özay Kocak**, combining banking knowledge, requirements analysis and AI-assisted software development. AI tools supported the development process; the application does not offer an AI investment adviser, LLM-driven trading or real-market forecasts.

[V1 case study](docs/project_background.md) · [V1 five-minute review](#a-five-minute-review) · [Run V1 (Python)](#installation-and-first-run) · [V1 portfolio descriptions](docs/portfolio_profile.md)

![Historical V1 screenshot — Markets: live quotes, company drivers, price history and trading controls](docs/assets/markets.png)

## What is Kocak Markets?

Kocak Markets combines a financial terminal with an evolving economic world. Follow a country's inflation and interest rates, inspect a company's fundamentals and supply chain, compare financial instruments, and see how your positions develop over time. The application generates its own countries, companies, prices and events; it uses no live market feed.

The initial world contains **20 countries, 16 sectors and 1,280 companies**, plus **34 raw resources and 90 products/services**. Markets include equities, country and sector indices, funds/ETFs, FX, government and corporate bonds, crypto assets and derivatives. These are starting-world counts; companies and instruments can change during play.

**Status: Feature Complete / Feature Freeze for the current portfolio scope.** The supported application is the Python/Qt desktop version. Start with the [installation instructions](#installation-and-first-run), or read the [case study](docs/project_background.md) for the development journey.

Kocak Markets continues the existing V1 project, previously named **Kojak Street**. This is a presentation rename, with the existing simulation, save formats and technical history retained. Package version `0.2.0` is unchanged; it is separate from the V1 product baseline. Historical reports retain their original names and measurement dates.

## A five-minute review

| Perspective | What to inspect | Evidence |
| --- | --- | --- |
| Banking and financial analysis | Interest rates, credit, company fundamentals and portfolio exposure | [Product tour](docs/demo_scenarios.md), [model assumptions](docs/model_assumptions.md) |
| Business analysis | Requirements, acceptance criteria, diagnosis and scope decisions | [Case study](docs/project_background.md) |
| AI-assisted development | Human ownership, generated implementation, verification and rejected approaches | [Role and workflow](docs/project_background.md#my-role-and-the-development-workflow) |
| Technical review | Runtime ownership, analytical history and save continuity | [Architecture](docs/architecture.md), [rename verification](docs/rename-report-2026-10-25.md) |

For a quick review, inspect the screenshots, read the case study's role and performance sections, then use one guided demo scenario. The technical documents preserve implementation detail and known limitations for a deeper discussion.

## Why I built it

I am Özay Kocak, a trained banker with experience in customer service and financial advisory work. During a career break and personal learning period, I wanted to turn my interest in economics, politics and financial markets into something people could explore.

The first idea was a small stock-market game. It grew through requirements-driven iteration into a broader simulation and a practical learning project in software and product development. AI-assisted tools supported planning, implementation, debugging and testing. I remained responsible for the product direction, economic concepts, requirements, hypotheses, validation and trade-offs. The [case study](docs/project_background.md) explains that work with concrete examples.

## What you can explore

| Area | In the application |
| --- | --- |
| Countries and macroeconomics | Growth, inflation, rates, unemployment, fiscal and monetary conditions, credit ratings, expectations and market psychology |
| Companies and production | Revenue, free cash flow, debt, distress, production recipes, inventories, shortages and regional trade |
| Markets and credit | Equities, indices, fund flows, FX, sovereign/corporate bonds, options, futures, forwards, swaps and CDS |
| Portfolio | Spot and leveraged long/short positions, FX balances, valuation, PnL, margin, liquidation and settlement |
| Society | Population, birth/death rates and realized growth; Basic, Skilled and Highly Qualified workforce supply, company demand and coverage |
| Politics V1 | Seven government systems, parties, competitive elections where applicable, government/coalition formation, descriptive economic/social ideology axes and political stability |
| History | Price charts, country/product analytics, structural events, checkpoints and persistent economic history |

Workforce shortages have a bounded **monthly** company effect. Headline unemployment remains a separate macroeconomic measure; workforce coverage is not an unemployment rate. Politics uses monthly and event-based updates with sparse history. Its proposed government-bond risk premium is **disabled** because the historical bond/curve/fund/derivative consistency gate was not satisfied.

The player is a **retail investor**: ordinary trades and holdings do not move the world economy or global prices. Portfolio accounting, payouts, margin and settlement remain active. Simulated institutional fund flows still belong to the world's price formation.

## Three starting worlds

The chooser labels are **GENESIS WORLD**, **HETEROGENEOUS WORLD** and **ESTABLISHED WORLD**.

| Mode | Starting experience |
| --- | --- |
| Genesis | A common, symmetric macro and company-size baseline on Day 1. Individual company attributes and subsequent outcomes still vary. |
| Heterogeneous | Controlled country population/GDP/productivity and company-size diversity on Day 1. Initial global budgets are preserved; no pre-simulation history is invented. |
| Established | 50, 75 or 100 years of generated historical development before the player enters. A coarse yearly/monthly historical model is followed by **365 real daily simulation steps** as burn-in. |

Established is a hybrid historical generator, not decades of the full daily production engine. It runs in a separate process and produces a verified world bundle. Generation can be cancelled and restarted; partial-generation resume is outside the current scope.

## Selected product views

All six documentation images come from the current application: Heterogeneous World, seed 1729, after 75 actual daily steps, on **17 March 1990**. The portfolio contains a real small spot purchase. The politics image correctly labels the initial mandate allocation; no election has yet occurred in that country.

| Company fundamentals | Country history |
| --- | --- |
| ![Historical V1 screenshot — Company price, fundamentals and credit information](docs/assets/company-detail.png) | ![Historical V1 screenshot — Country macroeconomic charts](docs/assets/country.png) |

![Historical V1 screenshot — Society and Politics: demographics, workforce coverage, government and initial mandates](docs/assets/society-politics.png)

| Production and supply chains | Portfolio and exposure |
| --- | --- |
| ![Historical V1 screenshot — Resource production, demand, inventories and pressure](docs/assets/supply-chain.png) | ![Historical V1 screenshot — A real spot holding with valuation and PnL](docs/assets/portfolio.png) |

## How it works

Python implements the economic model; PySide6 and pyqtgraph provide the desktop interface; DuckDB stores analytical history. Normal startup gives a separate live process ownership of one mutable world. The interface receives global status, current rows for its active view and details requested for the selected entity or tab. It requests deeper chart history separately.

```mermaid
flowchart LR
    G[World generation] --> W[Live worker: economic world and player accounting]
    U[Qt desktop UI] -->|Commands and visible scope| W
    W -->|Current visible state| U
    W -->|Immutable rows and durable journal| P[Single ordered writer]
    P --> D[(DuckDB history)]
    D -->|Requested history| W
```

Economic, initialization and player-specific random streams have explicit boundaries. Workforce and politics add monthly/event state without restoring a daily mirror of every hidden view. **Speculative next-day precomputation is not enabled**: its isolated prototype failed the sustained cost/readiness test. See [architecture](docs/architecture.md) for modules and boundaries.

## Performance engineering

Visible stutter led to measurement of the whole transition, including state preparation, history, transfer, rendering and persistence. Broad synchronization was doing substantial work for data the player was not viewing. On-demand projection, bounded chart updates, cached lookups and a durable ordered writer addressed those measured costs.

One matched **native Windows, mature-world** on-demand comparison reduced ordinary-day transition median from **2,271 ms to 445 ms**; the after series contained 37 ordinary days. A later matched native pass measured **398 ms to 291 ms** across its own 37 ordinary-day samples. These are separate experiments, not one combined speedup.

The latest Politics control used **headless runtime execution with persistence active** over 90 consecutive days: ordinary-day median was approximately **161 ms**, the monthly politics phase **0.263 ms**, and one election phase **0.403 ms**. These measure different boundaries from native GUI latency. Report days, flushes, cold navigation, Save/Load and backpressure can take longer. Computation time is also separate from the intentionally visible in-game day duration.

The [case study](docs/project_background.md#challenge-2-investigating-visible-stutter) includes the progression, failed approaches and measurement conditions; [dated engineering reports](docs/portfolio-closeout-2026-10-08.md#evidence-and-historical-reports) retain the detailed evidence.

## Reliability and saves

The **25 October 2026** rename verification passed **all 732 existing tests** in one complete local run under Windows and Python 3.12.14. Additional checks passed for the real chooser/live-worker startup, all nine views, trading, Save/Load continuation and an installed wheel started outside the checkout. The [change and verification report](docs/rename-report-2026-10-25.md) records the environment, coverage and limits. Earlier test results and publication fixes remain documented in the [8 October closeout](docs/portfolio-closeout-2026-10-08.md).

Validation includes seeded replay, exact world/RNG comparisons, 365-day runs, 5/20/50-year coarse-history checks with 365-day burn-in, multi-seed checks, Save/Load continuation, UI navigation, journal replay and actual subprocess crash probes. [Current verification and its limits](docs/portfolio-closeout-2026-10-08.md) distinguish these checks from historical counts and remote CI.

The live writer journals a materialized batch durably before publishing it, then commits it through the single DuckDB owner. Save, Load, history queries and shutdown use ordered barriers. A bounded queue applies backpressure; durability is not replaced by an in-memory queue.

Current **V9 checkpoints** preserve required bounded computational history and RNG state. Checkpoint and matching DuckDB history belong together: the save is not a backup of the whole analytical archive. Compatible older saves have explicit migration paths, but data omitted by an older writer cannot be reconstructed. Reproducibility requires the same model and compatible dependency versions. See [model assumptions and save semantics](docs/model_assumptions.md).

## Installation and first run

Use **Python 3.11 or 3.12** with a graphical desktop. The package requires Python >=3.11; local release checks use **Windows and Python 3.12.14**. The CI workflow targets Windows/Linux on 3.11/3.12; workflow configuration alone does not establish a passing run. Linux also needs Qt's system libraries.

From a checkout, in Windows PowerShell:

```powershell
python -m venv .venv
.\.venv\Scripts\python.exe -m pip install --upgrade pip setuptools wheel
.\.venv\Scripts\python.exe -m pip install -e ".[dev]"
.\.venv\Scripts\python.exe kojakstreet_qt_launcher.py
```

Alternatively launch the installed entry point: `.\.venv\Scripts\kojakstreet-qt.exe`. On Linux, use `.venv/bin/python` and `.venv/bin/kojakstreet-qt`.

The distribution name `kojakstreet`, import namespace `src/kojakstreet`, launcher and command retain their technical names for compatibility. `KOJAKSTREET_DATA_DIR`, default storage paths, `spielstand.dat` and `kojakstreet.duckdb` are unchanged. The checkout folder and experimental frozen-build identity also remain unchanged. Public product branding is **Kocak Markets**; no repository rename is required to run it.

Choose Genesis World, seed 1729, for a common starting baseline; choose Heterogeneous for immediate size diversity. Run through the first monthly report on the 15th, pause, open a company detail and place a small spot trade. Explore Macro → country → Society & Politics, Supply Chain and Portfolio. Dense tables may require scrolling on smaller displays. [Demo scenarios](docs/demo_scenarios.md) provide a short guided tour.

Source and Python wheel are the supported delivery paths. The experimental frozen Windows executable is **not release-approved**; its earlier startup smoke did not finish.

To build and install a wheel in another environment:

```powershell
.\.venv\Scripts\python.exe -m pip wheel . --no-deps --wheel-dir dist
python -m venv .venv-wheel
.\.venv-wheel\Scripts\python.exe -m pip install dist/kojakstreet-0.2.0-py3-none-any.whl
.\.venv-wheel\Scripts\kojakstreet-qt.exe
```

Dependencies include NumPy, DuckDB, PySide6 and pyqtgraph. [requirements-tested-py312.txt](requirements-tested-py312.txt) records tested direct versions, not a complete cross-platform lockfile. The application uses a local data directory; set `KOJAKSTREET_DATA_DIR` to isolate a demo or test.

Useful checks from a development installation:

```powershell
.\.venv\Scripts\python.exe -m pytest -q
.\.venv\Scripts\python.exe -m compileall -q src tests tools
.\.venv\Scripts\python.exe tools/wheel_smoke.py
.\.venv\Scripts\python.exe tools/source_smoke.py --output .cache/source-smoke.json
```

The source smoke exercises the real chooser/live-worker path, trading, a monthly report, Save/Load continuation and shutdown. The wheel smoke checks installed imports outside the checkout. See the [CI workflow](.github/workflows/ci.yml).

## Scope and limitations

This is a synthetic learning and portfolio project. Internal consistency is not evidence of empirical forecasting or calibrated pricing accuracy. It is unsuitable for real investment decisions or regulatory use. Transaction fees, taxes and slippage are excluded; derivative and credit models are deliberately simplified.

Workforce uses aggregate equivalents rather than individual people, wage bargaining, migration or education cohorts. Politics V1 is descriptive and event-based; it is not a political grand-strategy game. A separate housing/real-estate market is outside the completed scope, although real-estate companies are part of the equity sectors. Precomputation and the political bond premium remain disabled for the reasons documented above.

Feature freeze defines the delivered portfolio scope; it does not rule out future development. `src/kojakstreet` contains the supported application; `daten.py` and `speicher.py` remain active compatibility modules. The old root-level Tkinter application is not the supported entry point.

**Author:** Özay Kocak · Banking, business analysis and self-directed product/software learning. Built through domain knowledge, AI-assisted implementation, measurement and iterative validation.

Read the [case study](docs/project_background.md), [architecture](docs/architecture.md) and [model assumptions](docs/model_assumptions.md). The V1 edition is released under the [MIT License](LICENSE).
