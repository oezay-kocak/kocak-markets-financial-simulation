//! Read-only V1 Macro/CountryDetail and SocietyPolitics projections.
use crate::{
    finance_view::{label, number as n, text},
    opening::CountryMacro,
    python_numeric::sum,
    world_start::GenesisWorld,
};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::BTreeSet;

#[derive(Debug, Serialize)]
pub struct MacroRow {
    pub growth_basis:String,
    pub inflation_basis:String,
    pub region: String,
    pub gdp: f64,
    pub growth: Option<f64>,
    pub rate: f64,
    pub inflation: f64,
    pub unemployment: f64,
    pub balance_sheet: f64,
    pub debt_to_gdp: f64,
    pub credit_growth: f64,
    pub expected_growth: f64,
    pub expected_inflation: f64,
    pub expected_rate: f64,
    pub macro_surprise: f64,
    pub rating: String,
    pub default_probability: f64,
    pub policy_signal: String,
    pub risk_signal: String,
}
pub fn policy_signal(rate: f64, inflation: f64, growth: f64) -> &'static str {
    if inflation > 0.035 && rate < 0.05 {
        "Behind Curve"
    } else if inflation > 0.03 && rate >= 0.05 {
        "Tight"
    } else if growth < 0.0 && rate <= 0.025 {
        "Easing"
    } else if growth < 0.0 {
        "Growth Support"
    } else {
        "Stable"
    }
}
pub fn risk_signal(inflation: f64, growth: f64, unemployment: f64) -> &'static str {
    if inflation > 0.04 {
        "Inflation Risk"
    } else if growth < 0.0 {
        "Recession Risk"
    } else if unemployment > 0.08 {
        "Labor Stress"
    } else if growth > 0.03 && inflation < 0.025 {
        "Expansion"
    } else {
        "Balanced"
    }
}
fn row(region: &str, a: &CountryMacro) -> MacroRow {
    let rating = crate::ratings::normalize_rating(Some(&a.rating));
    MacroRow {
        growth_basis:crate::aggregate_activity::basis(a),        inflation_basis:String::new(),
        region: region.into(),
        gdp: a.bip_abs,
        growth: crate::stable_markets::measured_growth(a),
        rate: a.zins,
        inflation: a.inflation,
        unemployment: a.arbeitslosigkeit,
        balance_sheet: a.balance_sheet,
        debt_to_gdp: a.debt_to_gdp,
        credit_growth: a.credit_growth,
        expected_growth: a.expected_growth,
        expected_inflation: a.expected_inflation,
        expected_rate: a.expected_rate,
        macro_surprise: a.macro_surprise_momentum,
        rating: rating.into(),
        default_probability: crate::ratings::default_probability(Some(rating)),
        policy_signal: policy_signal(a.zins, crate::stable_markets::inflation(a), crate::stable_markets::growth(a)).into(),
        risk_signal: risk_signal(crate::stable_markets::inflation(a), crate::stable_markets::growth(a), a.arbeitslosigkeit).into(),
    }
}
#[derive(Serialize)]
pub struct MacroView {
    pub countries: Vec<MacroRow>,
    pub average_growth: Option<f64>,
    pub average_rate: f64,
    pub average_inflation: f64,
    pub average_unemployment: f64,
    pub average_default_probability: f64,
}
pub fn overview(w: &GenesisWorld) -> MacroView {
    let countries: Vec<_> = w
        .finance
        .opening
        .countries
        .iter()
        .map(|r|{let mut row=row(&r.country,&r.values);row.inflation_basis=crate::prices::basis(w,&r.country);row})
        .collect();
    let count = countries.len().max(1) as f64;
    MacroView {
        average_growth: if crate::stable_markets::enabled(w){crate::stable_markets::global_growth(w)}else{Some(sum(countries.iter().filter_map(|r|r.growth))/count)},
        average_rate: sum(countries.iter().map(|r| r.rate)) / count,
        average_inflation: sum(countries.iter().map(|r| r.inflation)) / count,
        average_unemployment: sum(countries.iter().map(|r| r.unemployment)) / count,
        average_default_probability: sum(countries.iter().map(|r| r.default_probability)) / count,
        countries,
    }
}
pub fn country<'a>(w: &'a GenesisWorld, region: &str) -> Result<&'a CountryMacro, String> {
    w.finance
        .opening
        .countries
        .iter()
        .find(|r| r.country == region)
        .map(|r| &r.values)
        .ok_or_else(|| "Dieses Land ist in der laufenden Welt nicht vorhanden.".into())
}
pub fn product_name(w: &GenesisWorld, code: &str) -> String {
    let name = w
        .finance
        .opening
        .commodities
        .iter()
        .find(|r| r.ticker == code)
        .map(|r| r.asset.name.as_str())
        .or_else(|| {
            w.finance
                .opening
                .products
                .iter()
                .find(|r| r.code == code)
                .map(|r| r.asset.name.as_str())
        })
        .unwrap_or(code);
    format!("{code} {}", label(name))
}
#[derive(Debug, Serialize)]
pub struct ProductionRow {
    pub code: String,
    pub name: String,
    pub produced: f64,
    pub demanded: f64,
    pub gap: f64,
}
#[derive(Debug, Serialize)]
pub struct TradeRow {
    pub code: String,
    pub name: String,
    pub exports: f64,
    pub imports: f64,
    pub net: f64,
    pub partners: Vec<String>,
}
#[derive(Debug, Serialize)]
pub struct SectorRow {
    pub sector: String,
    pub name: String,
    pub focus: f64,
    pub capacity: f64,
    pub utilization: f64,
    pub trend: f64,
}
#[derive(Debug, Serialize)]
pub struct CountryDetail {
    pub fiscal_policy:Value,
    pub sovereign:Value,
    pub energy:Option<crate::energy::View>,
    pub prices:Value,
    pub property:Value,
    pub region: String,
    pub subtitle: String,
    pub rating: String,
    pub default_probability: f64,
    pub trade_balance: f64,
    pub import_dependency: f64,
    pub debt_to_gdp: f64,
    pub credit_growth: f64,
    pub population: f64,
    pub production: Vec<ProductionRow>,
    pub trade: Vec<TradeRow>,
    pub sectors: Vec<SectorRow>,
    pub society: Value,
    pub banking:Value,
    pub politics: Value,
}
pub fn detail(w: &GenesisWorld, region: &str) -> Result<CountryDetail, String> {
    let m = country(w, region)?;
    let a = m.activity.as_ref().ok_or("Länderaktivität fehlt.")?;
    let mut production: Vec<_> = a
        .regional_supply
        .keys()
        .chain(a.regional_demand.keys())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(|code| {
            let produced = a.regional_supply.get(code).copied().unwrap_or(0.0);
            let demanded = a.regional_demand.get(code).copied().unwrap_or(0.0);
            ProductionRow {
                code: code.clone(),
                name: product_name(w, code),
                produced,
                demanded,
                gap: produced - demanded,
            }
        })
        .collect();
    production.sort_by(|a, b| {
        b.gap
            .abs()
            .total_cmp(&a.gap.abs())
            .then(a.code.cmp(&b.code))
    });
    production.truncate(80);
    let mut trade: Vec<_> = a
        .exports
        .keys()
        .chain(a.imports.keys())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(|code| {
            let exports = a.exports.get(code).copied().unwrap_or(0.0);
            let imports = a.imports.get(code).copied().unwrap_or(0.0);
            TradeRow {
                code: code.clone(),
                name: product_name(w, code),
                exports,
                imports,
                net: exports - imports,
                partners: a
                    .trade_partner_details
                    .get(code)
                    .map(|p| p.iter().take(3).map(|(name, _)| name.to_string()).collect())
                    .unwrap_or_default(),
            }
        })
        .collect();
    trade.sort_by(|a, b| {
        b.net
            .abs()
            .total_cmp(&a.net.abs())
            .then(a.code.cmp(&b.code))
    });
    trade.truncate(80);
    let mut focus: Vec<_> = a.economic_profile.sector_focus.0.iter().collect();
    focus.sort_by(|a, b| b.1.total_cmp(&a.1));
    let sectors = focus
        .into_iter()
        .map(|(sector, strength)| {
            let assets: Vec<_> = w
                .finance
                .market
                .companies
                .iter()
                .filter(|r| r.asset.land == region && r.asset.branche == *sector)
                .map(|r| &r.asset)
                .collect();
            SectorRow {
                sector: sector.clone(),
                name: label(sector),
                focus: *strength,
                capacity: sum(assets.iter().map(|a| a.production.production_capacity)),
                utilization: if assets.is_empty() {
                    0.0
                } else {
                    sum(assets.iter().map(|a| a.production.capacity_utilization))
                        / assets.len() as f64
                },
                trend: sum(assets
                    .iter()
                    .map(|a| a.activity.as_ref().map_or(0.0, |a| a.capacity_growth))),
            }
        })
        .collect();
    Ok(CountryDetail {
        sovereign:crate::sovereign::view(m),
        fiscal_policy:crate::fiscal_policy::view(m),
        energy:crate::energy::view(w,region),
        prices:crate::prices::view(w,region),
        property:crate::property::view(w,region),
        region: region.into(),
        subtitle: label(&a.main_sector),
        rating: m.rating.clone(),
        default_probability: crate::ratings::default_probability(Some(&m.rating)),
        trade_balance: a.trade_balance,
        import_dependency: a.import_dependency,
        debt_to_gdp: m.debt_to_gdp,
        credit_growth: m.credit_growth,
        population: m.bevoelkerung,
        production,
        trade,
        sectors,
        society: {let mut value=society(m);value["fulfilment"]=json!(crate::households::national_fulfilment(&w.finance,region));value},
        banking:a.banking.as_ref().map_or(Value::Null,|s|crate::releases::banking_view(w,s)),
        politics: politics(a.politics.as_ref()),
    })
}
pub fn society(m: &CountryMacro) -> Value {
    let Some(a) = &m.activity else {
        return json!({});
    };
    let Some(wf) = &a.workforce else {
        return json!({});
    };
    let h=a.households.as_ref().expect("W05 initialized");let b=crate::households::budget(m);
    let deposits = crate::households::estimated_deposits(h.liquid, b.income);
    json!({"model_version":2,"population":m.bevoelkerung,"birth_rate":a.birth_rate,"death_rate":a.death_rate,
        "population_growth":if wf.population_interval_years!=0.0 {Some(m.population_growth)}else{None},
        "population_interval_years":wf.population_interval_years,"population_interval_end":wf.population_interval_end,
        "population_growth_annualized":if wf.population_interval_years!=0.0 {Some(wf.population_growth_annualized)}else{None},
        "unemployment":m.arbeitslosigkeit,"last_aggregation_date":wf.last_aggregation_date,
        "working_age":b.working_age,"employed":b.employed,"not_employed":b.not_employed,
        "labor_demand":wf.demand.get("aggregate"),"labor_coverage":wf.coverage.get("aggregate"),
        "net_income":crate::households::net_income(m),"price_index":100.0*h.price_factor,"liquid":h.liquid,
        "estimated_deposits":deposits,"other_reserves":h.liquid-deposits,
        "monthly_income":b.income,"planned_consumption":b.consumption,"planned_savings":b.savings,
        "investment_potential":0.30*b.savings,"fulfilment":crate::households::fulfilment(m),
        "completed_month":h.last_day.as_ref().and_then(|d|crate::history::parse_date(d).ok()).and_then(|d|crate::households::completed(m,d+chrono::Duration::days(1)))})
}
pub fn politics(p: Option<&Value>) -> Value {
    let Some(p) = p.filter(|p| p.as_object().is_some_and(|p| !p.is_empty())) else {
        return json!({});
    };
    let parties = p["parties"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let ids = p["government_ids"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let selected: Vec<_> = parties.iter().filter(|a| ids.contains(&a["id"])).collect();
    let total = sum(selected.iter().map(|a| n(a, "mandate_share")));
    let axes = if selected.is_empty() {
        p["leadership_axes"].clone()
    } else {
        json!([
            sum(selected
                .iter()
                .map(|a| n(a, "economic_axis") * n(a, "mandate_share")))
                / total,
            sum(selected
                .iter()
                .map(|a| n(a, "social_axis") * n(a, "mandate_share")))
                / total
        ])
    };
    let system = match text(p, "system") {
        "parliamentary_democracy" => "Parliamentary Democracy",
        "presidential_democracy" => "Presidential Democracy",
        "semi_presidential_democracy" => "Semi-Presidential Democracy",
        "constitutional_monarchy" => "Constitutional Monarchy",
        "absolute_monarchy" => "Absolute Monarchy",
        "one_party_state" => "One-Party State",
        "authoritarian_republic" => "Authoritarian Republic",
        _ => "",
    };
    let parties:Vec<_>=parties.iter().map(|a|json!({"id":a["id"],"name":a["name"],"mandate_share":a["mandate_share"],"latest_vote_share":a["latest_vote_share"]})).collect();
    json!({"system":system,"system_code":p["system"],"stability":p["stability"],"political_stability":p["political_stability"],"macro_pressure":p["macro_pressure"],"status":p["government_status"],"government_ids":p["government_ids"],"executive_id":p["executive_id"],"ideology":axes,"economic_label":ideology_label(axes[0].as_f64().unwrap_or(0.0),true),"social_label":ideology_label(axes[1].as_f64().unwrap_or(0.0),false),"next_election":p["next_election"],"next_review":p["next_review"],"activated_on":p["activated_on"],"provenance":p["provenance"],"revision":p["revision"],"result_date":p["last_election"],"result_type":p["latest_result"].get("election_type"),"parties":parties})
}

pub fn ideology_label(value: f64, economic: bool) -> &'static str {
    if economic {
        if value < -0.25 {
            "Interventionist"
        } else if value > 0.25 {
            "Market Liberal"
        } else {
            "Balanced"
        }
    } else if value < -0.25 {
        "Progressive"
    } else if value > 0.25 {
        "Conservative"
    } else {
        "Balanced"
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct PlotPoint {
    pub date: String,
    pub value: f64,
}
#[derive(Debug, Serialize)]
pub struct CountryChart {
    pub key: String,
    pub title: String,
    pub color: String,
    pub unit: String,
    pub points: Vec<PlotPoint>,
    pub fallback: bool,
}
pub const CHARTS: [(&str, &str, &str, &str, &str, f64); 8] = [
    (
        "inflation",
        "Inflation",
        "inflation",
        "INF",
        "#f59e0b",
        100.0,
    ),
    ("gdp", "Growth", "bip_abs", "BIP", "#14b8a6", 1.0),
    (
        "unemployment",
        "Unemployment",
        "arbeitslosigkeit",
        "ALO",
        "#f43f5e",
        100.0,
    ),
    ("rate", "Rate", "zins", "ZINS", "#22d3ee", 100.0),
    (
        "trade_balance",
        "Trade Balance",
        "trade_balance",
        "",
        "#8b5cf6",
        1.0,
    ),
    (
        "import_dependency",
        "Import Dependency",
        "import_dependency",
        "",
        "#eab308",
        100.0,
    ),
    (
        "debt_gdp",
        "Debt/GDP",
        "debt_to_gdp",
        "DEBT_GDP",
        "#f97316",
        100.0,
    ),
    (
        "credit",
        "Credit Growth",
        "credit_growth",
        "CREDIT",
        "#38bdf8",
        100.0,
    ),
];
pub fn fallback_history(
    w: &GenesisWorld,
    region: &str,
    key: &str,
    range: usize,
) -> Result<Vec<PlotPoint>, String> {
    let m = country(w, region)?;
    let a = m.activity.as_ref().ok_or("Länderaktivität fehlt.")?;
    let (_, _, _, suffix, _, _) = CHARTS
        .iter()
        .find(|s| s.0 == key)
        .ok_or("Unbekannte Länderkennzahl.")?;
    fn plot<'a, T: AsRef<str> + 'a>(points: impl ExactSizeIterator<Item=&'a (f64, T, T)>, range: usize) -> Vec<PlotPoint> {
        let skip = if range > 0 { points.len().saturating_sub(range) } else { 0 };
        points.skip(skip)
            .map(|p| PlotPoint { date: p.1.as_ref().to_owned(), value: p.0 }).collect()
    }
    Ok(match key {
        "trade_balance" => plot(a.trade_balance_history.iter(), range),
        "import_dependency" => plot(a.import_dependency_history.iter(), range),
        _ => w.finance.opening.macro_history.get(&format!("{region}_{suffix}"))
            .map_or_else(Vec::new, |points| plot(points.iter(), range)),
    })
}
pub fn chart_with_provider(
    w: &GenesisWorld,
    region: &str,
    key: &str,
    range: usize,
    provider: Vec<PlotPoint>,
) -> Result<CountryChart, String> {
    if ![0, 365, 1825].contains(&range) {
        return Err("Unbekannter V1-Länderzeitraum.".into());
    }
    let (_, title, field, _, color, multiplier) = CHARTS
        .iter()
        .find(|s| s.0 == key)
        .ok_or("Unbekannte Länderkennzahl.")?;
    let m = country(w, region)?;
    let mut points = if provider.len() >= 2 {
        provider
    } else {
        fallback_history(w, region, key, range)?
    };
    let fallback = points.len() < 2;
    if fallback {
        let value = match *field {
            "inflation" => m.inflation,
            "bip_abs" => m.bip_abs,
            "arbeitslosigkeit" => m.arbeitslosigkeit,
            "zins" => m.zins,
            "debt_to_gdp" => m.debt_to_gdp,
            "credit_growth" => m.credit_growth,
            "trade_balance" => m.activity.as_ref().map_or(0.0, |a| a.trade_balance),
            "import_dependency" => m.activity.as_ref().map_or(0.0, |a| a.import_dependency),
            _ => 0.0,
        };
        points = vec![
            PlotPoint {
                date: String::new(),
                value
            };
            2
        ];
    }
    for p in &mut points {
        p.value *= multiplier;
    }
    Ok(CountryChart {
        key: key.into(),
        title: (*title).into(),
        color: (*color).into(),
        unit: if *multiplier == 100.0 { "%" } else { "" }.into(),
        points,
        fallback,
    })
}
#[derive(Debug, Serialize)]
pub struct RegionalMetric {
    pub label: String,
    pub value: f64,
    pub points: Vec<PlotPoint>,
    pub change: f64,
    pub color: String,
}
#[derive(Debug, Serialize)]
pub struct RegionalDetail {
    pub region: String,
    pub kind: String,
    pub code: String,
    pub name: String,
    pub partners: Vec<String>,
    pub metrics: Vec<RegionalMetric>,
}
pub fn regional_detail(
    w: &GenesisWorld,
    region: &str,
    kind: &str,
    code: &str,
) -> Result<RegionalDetail, String> {
    let m = country(w, region)?;
    let a = m.activity.as_ref().ok_or("Länderaktivität fehlt.")?;
    let (specs, current) = match kind {
        "production" => {
            if !a.regional_supply.contains_key(code) && !a.regional_demand.contains_key(code) {
                return Err("Produktionsposition fehlt.".into());
            }
            let s = a.regional_supply.get(code).copied().unwrap_or(0.0);
            let d = a.regional_demand.get(code).copied().unwrap_or(0.0);
            (
                [
                    ("Produced", "produced"),
                    ("Demanded", "demanded"),
                    ("Gap", "gap"),
                ],
                [s, d, s - d],
            )
        }
        "trade" => {
            if !a.exports.contains_key(code) && !a.imports.contains_key(code) {
                return Err("Handelsposition fehlt.".into());
            }
            let e = a.exports.get(code).copied().unwrap_or(0.0);
            let i = a.imports.get(code).copied().unwrap_or(0.0);
            (
                [
                    ("Exports", "exports"),
                    ("Imports", "imports"),
                    ("Net", "net"),
                ],
                [e, i, e - i],
            )
        }
        _ => return Err("Unbekannte Länderansicht.".into()),
    };
    let colors = ["#14b8a6", "#22d3ee", "#8b5cf6"];
    let metrics = specs
        .into_iter()
        .enumerate()
        .map(|(i, (label, key))| {
            let h = a.regional_history.get(code).and_then(|h| h.get(key));
            let mut points: Vec<_> = h
                .into_iter()
                .flatten()
                .skip(h.map_or(0, |h| h.len().saturating_sub(180)))
                .map(|p| PlotPoint {
                    date: String::new(),
                    value: p.0,
                })
                .collect();
            if points.len() < 2 {
                points = vec![
                    PlotPoint {
                        date: String::new(),
                        value: current[i]
                    };
                    2
                ];
            }
            let previous = points[if points.len() > 30 {
                points.len() - 31
            } else {
                0
            }]
            .value;
            let change = if previous != 0.0 {
                (points.last().unwrap().value - previous) / previous.abs() * 100.0
            } else {
                0.0
            };
            RegionalMetric {
                label: label.into(),
                value: current[i],
                points,
                change,
                color: colors[i].into(),
            }
        })
        .collect();
    Ok(RegionalDetail {
        region: region.into(),
        kind: kind.into(),
        code: code.into(),
        name: product_name(w, code),
        partners: if kind == "trade" {
            a.trade_partner_details
                .get(code)
                .map(|p| p.iter().take(4).map(|(name, _)| name.to_string()).collect())
                .unwrap_or_default()
        } else {
            vec![]
        },
        metrics,
    })
}
