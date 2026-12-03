# Kocak Markets 2

Kocak Markets 2 is a Windows desktop simulation of a fictional economy. Follow how company conditions, production and country-level indicators relate to markets, then manage positions and financing in a simulated portfolio. The application uses Rust, Tauri, React and TypeScript, and its markets use synthetic data.

[Portfolio case study](CASE-STUDY.md) · [RC2 notes](RELEASE-NOTES.md) · [Build from source](BUILD-WINDOWS.md) · [Windows quick start for an existing package](QUICK-START.txt)

## A short review

1. Create a **Young World**. The verified RC2 acceptance run generated 170 countries and 6,825 companies in one run. The company count depends on the generated world.
2. Open **Markets** and inspect a stock's Fundamentals alongside its price history. The reported figures come from the simulation. You can follow the same economy through the supply-chain and macro workspaces.
3. Advance one simulated day and open **Forex → ARS/GD**. The chart can be empty at world creation. Advancing the clock produces observations, and the preview adapts when its panel changes width.
4. Open **Portfolio** to inspect positions or use the trading and financing controls. Save the world and load it in a new session to continue from the saved simulation step.

## What changed since V1

V1 already connected production, markets, credit and portfolios. V2 expands the generated world and adds an hourly simulation clock, exchange-specific session rules, and an explicit link between the current world, retained chart views and saved state. Those changes make it possible to inspect an intraday event without losing the longer economic context. They also make updating, saving and restoring the simulation harder. The [case study](CASE-STUDY.md) explains the design decisions and their verification.

The source build targets Windows x64. The [build instructions](BUILD-WINDOWS.md) describe the toolchain and the pinned DuckDB dependency. RC2 package notes cover the unsigned executable and the WebView2 and Visual C++ x64 runtime requirements.

## Rights and history

The V2 application code is proprietary and available for public inspection. Component licenses and data attribution are in [third-party notices](rc-notices/README.txt). The V1 MIT license applies to the historical Python edition and identified V1 material. [Browse the V1 archive](https://github.com/oezay-kocak/kocak-markets-financial-simulation/tree/b3d58e4478c3ece5121f86a86aee3d51eb5f5c80).
