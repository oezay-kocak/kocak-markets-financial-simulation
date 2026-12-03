# W01 data attribution

The separate derived database `crates/engine/data/w01-countries.json` contains
country names, geographic reference attributes and currency-name references
derived from mledoze/countries: https://github.com/mledoze/countries.
That database and this derived database are provided under ODbL 1.0;
the full license accompanies this notice in `w01-country-data-ODbL-1.0.txt`.
This database license does not designate the Rust/TypeScript application code.
The editable derived database is supplied as ordinary JSON. Changes include the
UN193 selection excluding both observers, historical and fictional independent
currency assignments, and added World Bank reference values. Reproduction uses
`tools/w01_catalog.py` and the source references recorded in the W01 lab.

Population 2024 (SP.POP.TOTL) and land area 2024 (AG.LND.TOTL.K2):
World Bank World Development Indicators, https://data.worldbank.org/.
Reference sources include UN Population Division/national statistics and
FAOSTAT. CC BY 4.0 as identified on the indicator pages. The Nicaragua area
fallback comes from the supplementary country database rather than a missing
2024 World Bank value.

Map geometry in `src/worldGeography.json`: Natural Earth, 1:110m admin-0
countries, Public Domain. https://www.naturalearthdata.com/about/terms-of-use/.
Reduced properties and UN193 filtering; small countries without polygons in
this resolution are still represented by their geographic markers.

UN membership reference: https://research.un.org/en/unmembers.
Current/historical currency-name reference: SIX currency lists,
https://www.six-group.com/de/products-services/financial-information/market-reference-data/data-standards.html.
W01 currency identifiers include game-specific independent variants and are
not a claim that every fictional identifier is an official ISO currency code.
