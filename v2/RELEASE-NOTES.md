# Windows x64 RC2

- The Fundamentals grid formats prices, monetary amounts, counts and ratios by type. Numeric tooltips preserve the underlying value. Long description cards use the grid width.
- The FX price preview uses the detail panel width. Its vertical scale accounts for narrow ranges and flat series.
- Chart updates avoid redundant resizes and preserve the current instrument's last available history on a transient request failure.
- Trading calculations and stored engine values are unchanged.

## Windows demo

The portable Windows x64 build contains an unsigned executable and requires Microsoft's Evergreen WebView2 Runtime and Visual C++ v14 x64 runtime. Headless checks of the extracted package covered world creation, ARS/GD chart rendering and resizing, two hourly refreshes, and save/load in a separate process. Separate automated tests covered numeric formatting and delayed responses during instrument changes.
