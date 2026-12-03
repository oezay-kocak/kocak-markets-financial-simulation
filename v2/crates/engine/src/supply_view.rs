//! Read-only projections of V1 SupplyChainView and TradeMapView.
use crate::{
    companies::stable_unit_interval,
    finance_view::{display_text, label},
    python_numeric::sum,
    world_start::GenesisWorld,
};
use serde::Serialize;
use std::collections::BTreeSet;

#[derive(Clone, Debug, Serialize)]
pub struct SupplyRow {
    pub code: String,
    pub name: String,
    pub r#type: String,
    pub category: String,
    pub supply: f64,
    pub demand: f64,
    pub inventories: f64,
    pub shortage: f64,
    pub surplus: f64,
    pub imbalance: f64,
    pub pressure: f64,
    pub price: f64,
}
pub fn rows(w: &GenesisWorld) -> Vec<SupplyRow> {
    let mut rows = vec![];
    for a in &w.finance.opening.commodities {
        let q = a.asset.quantities.as_ref();
        let supply = crate::releases::raw_value(w,&a.ticker,"supply",q.map_or(a.asset.foerder_menge, |q| q.supply));
        let demand = crate::releases::raw_value(w,&a.ticker,"demand",q.map_or(0.0, |q| q.demand));
        rows.push(SupplyRow {
            code: a.ticker.clone(),
            name: label(&a.asset.name),
            r#type: "Commodity".into(),
            category: label(&a.asset.kategorie),
            supply,
            demand,
            inventories: crate::releases::raw_value(w,&a.ticker,"inventories",q.map_or(0.0, |q| q.inventories)),
            shortage: crate::releases::raw_value(w,&a.ticker,"shortage",q.map_or(0.0, |q| q.shortage)),
            surplus: (supply - demand).max(0.0) / demand.max(1.0),
            imbalance: balance(supply, demand),
            pressure: crate::releases::raw_value(w,&a.ticker,"price_pressure",q.map_or(0.0, |q| q.price_pressure)),
            price: a.asset.kurs,
        });
    }
    for a in &w.finance.opening.products {
        let q = &a.asset.quantities;
        rows.push(SupplyRow {
            code: a.code.clone(),
            name: label(&a.asset.name),
            r#type: product_type(&a.asset.kategorie).into(),
            category: label(&a.asset.kategorie),
            supply: q.supply,
            demand: q.demand,
            inventories: q.inventories,
            shortage: q.shortage,
            surplus: (q.supply - q.demand).max(0.0) / q.demand.max(1.0),
            imbalance: balance(q.supply, q.demand),
            pressure: q.price_pressure,
            price: q.price_index,
        });
    }
    rows
}
pub fn product_type(category: &str) -> &'static str {
    if [
        "Dienst",
        "Service",
        "Finance",
        "Finanzen",
        "Real Estate",
        "Immobilien",
        "Telecommunication",
        "Telekommunikation",
        "Crypto Network",
    ]
    .iter()
    .any(|v| category.contains(v))
    {
        "Service"
    } else {
        "Processed Product"
    }
}
pub fn balance(supply: f64, demand: f64) -> f64 {
    if demand > 0.0 {
        (demand - supply) / demand.max(1.0)
    } else {
        0.0
    }
}
pub fn matches(row: &SupplyRow, kind: &str, search: &str) -> bool {
    (if kind == "Imbalance" {
        row.imbalance.abs() > 0.03
    } else {
        row.r#type == kind
    }) && format!("{} {} {}", row.code, row.name, row.category)
        .to_lowercase()
        .contains(&search.trim().to_lowercase())
}
pub fn smooth(points: &[f64]) -> Vec<f64> {
    if points.len() < 4 {
        return points.to_vec();
    }
    let mut cleaned = points.to_vec();
    for i in 1..points.len() - 1 {
        let prev = cleaned[i - 1];
        let next = points[i + 1];
        let mid = (prev + next) / 2.0;
        let scale = mid.abs().max(1.0);
        if (prev - next).abs() / scale < 0.018 && (cleaned[i] - mid).abs() / scale > 0.028 {
            cleaned[i] = mid;
        }
    }
    let mut result = vec![cleaned[0]];
    for value in &cleaned[1..] {
        let prev = *result.last().unwrap();
        let alpha = if (value - prev).abs() / prev.abs().max(1.0) >= 0.08 {
            0.68
        } else {
            0.24
        };
        result.push(prev + (value - prev) * alpha);
    }
    result
}
pub fn monthly_change(h: &[f64]) -> f64 {
    if h.len() < 2 {
        return 0.0;
    }
    let prev = if h.len() > 30 { h[h.len() - 31] } else { h[0] };
    if prev != 0.0 {
        (h[h.len() - 1] - prev) / prev.abs() * 100.0
    } else {
        0.0
    }
}
#[derive(Debug, Clone)]
pub struct CompanyOutput {
    pub ticker: String,
    pub country: String,
    pub sector: String,
    pub code: String,
    pub quantity: f64,
}
pub fn current_outputs(w: &GenesisWorld) -> Vec<CompanyOutput> {
    let mut rows = vec![];
    for a in &w.finance.market.companies {
        if let Some(r)=a.asset.activity.as_ref().and_then(|a|a.realised.as_ref()) {
            for (code,quantity) in &r.outputs { rows.push(CompanyOutput { ticker:a.ticker.clone(),country:a.asset.land.clone(),sector:a.asset.branche.clone(),code:code.clone(),quantity:*quantity }); }
            continue;
        }
        let mix = &a.asset.production.output_mix.0;
        let total = sum(mix
            .iter()
            .filter(|(c, v)| !c.is_empty() && *v > 0.0)
            .map(|(_, v)| *v));
        if total > 0.0 {
            for (code, share) in mix {
                if !code.is_empty() && *share > 0.0 {
                    rows.push(CompanyOutput {
                        ticker: a.ticker.clone(),
                        country: a.asset.land.clone(),
                        sector: a.asset.branche.clone(),
                        code: code.clone(),
                        quantity: a.asset.production.production_capacity.max(0.0) * share / total,
                    });
                }
            }
        }
    }
    rows
}
/// Only current display weights for one selected good; no economic state/history copy.
pub struct CountryShareInputs {
    physical:bool,
    code:String,
    countries:Vec<(String,Vec<(String,f64)>,f64,f64)>,
    fallback:Vec<CompanyOutput>,
}
impl CountryShareInputs {
    pub fn capture(w:&GenesisWorld,code:&str)->Self {
        let countries=w.finance.opening.countries.iter().map(|c|{
            let a=c.values.activity.as_ref();
            let sectors=a.map(|a|a.economic_profile.sector_focus.0.clone()).unwrap_or_default();
            let product=a.and_then(|a|a.economic_profile.product_focus.0.iter().find(|(k,_)|k==code)).map_or(1.,|(_,v)|*v);
            let supply=a.and_then(|a|a.regional_supply.get(code)).copied().unwrap_or(0.);
            (c.country.clone(),sectors,product,supply)
        }).collect();
        let mut fallback=vec![];
        for a in &w.finance.market.companies {
            let p=&a.asset.production;
            let share=if p.output_mix.0.is_empty(){if p.specialization==code{1.}else{0.}}else{p.output_mix.0.iter().find(|(c,_)|c==code).map_or(0.,|(_,v)|*v)};
            if share>0. {fallback.push(CompanyOutput{ticker:a.ticker.clone(),country:a.asset.land.clone(),sector:a.asset.branche.clone(),code:code.into(),quantity:p.production_capacity*share});}
        }
        Self{physical:w.finance.opening.regional_trade.is_some(),code:code.into(),countries,fallback}
    }
    pub fn shares(&self,outputs:&[CompanyOutput])->Vec<(String,f64)> {
        let mut amounts=self.amounts(outputs);
        if !amounts.iter().any(|(_,v)|*v>0.) {amounts=self.amounts(&self.fallback);}
        if !amounts.iter().any(|(_,v)|*v>0.) {for (country,value) in &mut amounts {*value=self.countries.iter().find(|c|&c.0==country).map_or(0.,|c|c.3);}}
        let total=sum(amounts.iter().map(|(_,v)|*v));if total<=0. {return vec![];}
        amounts.into_iter().map(|(c,v)|(label(&c),v/total*100.)).collect()
    }
    fn amounts(&self,outputs:&[CompanyOutput])->Vec<(String,f64)> {
        if self.physical {return self.countries.iter().map(|c|(c.0.clone(),c.3)).collect();}
        let mut amounts:Vec<_>=self.countries.iter().map(|c|(c.0.clone(),0.)).collect();
        for row in outputs.iter().filter(|r|r.code==self.code) {
            let country=&row.country;let sector=&row.sector;if country.is_empty(){continue;}
            let context=self.countries.iter().find(|c|&c.0==country);
            let sf=context.and_then(|c|c.1.iter().find(|(k,_)|k==sector)).map_or(1.,|(_,v)|*v);
            let pf=context.map_or(1.,|c|c.2);
            let texture=0.52+stable_unit_interval(&format!("{country}:{sector}:{}:country-share",self.code))*1.18;
            let amount=(row.quantity*(sf*pf*texture).clamp(0.28,2.45)).max(0.);
            if let Some((_,v))=amounts.iter_mut().find(|(c,_)|c==country){*v+=amount;}else{amounts.push((country.clone(),amount));}
        }
        amounts
    }
}
pub fn country_shares(w:&GenesisWorld,code:&str,outputs:&[CompanyOutput])->Vec<(String,f64)> {CountryShareInputs::capture(w,code).shares(outputs)}
#[derive(Serialize)]
pub struct SupplyDetail {
    pub row: SupplyRow,
    pub produced: Vec<f64>,
    pub demanded: Vec<f64>,
    pub produced_change: f64,
    pub demanded_change: f64,
    pub countries: Vec<(String, f64)>,
    pub hide_countries: bool,
}
pub fn detail(
    w: &GenesisWorld,
    code: &str,
    provider: Option<(Vec<f64>, Vec<f64>)>,
    outputs: &[CompanyOutput],
) -> Result<SupplyDetail, String> {
    let row = rows(w)
        .into_iter()
        .find(|r| r.code == code)
        .ok_or("Unbekanntes Lieferkettengut.")?;
    let (p, d) = provider.unwrap_or_else(|| {
        let q = crate::real_economy::quantity(&w.finance, code);
        let values = |key: &str| {
            q.and_then(|q| q.histories.get(key))
                .map(|h| h.iter().map(|p| p.0).collect())
                .unwrap_or_default()
        };
        (values("supply_history"), values("demand_history"))
    });
    let produced = smooth(&p);
    let demanded = smooth(&d);
    let hide_countries = row.r#type == "Service" && row.category.contains("Crypto Network");
    Ok(SupplyDetail {
        produced_change: monthly_change(&produced),
        demanded_change: monthly_change(&demanded),
        countries: if hide_countries {
            vec![]
        } else {
            country_shares(w, code, outputs)
        },
        row,
        produced,
        demanded,
        hide_countries,
    })
}

const ORBIT: [&str; 20] = [
    "Nordmark",
    "Albionia",
    "Ardonia",
    "Valoria",
    "Romara",
    "Soleria",
    "Azaria",
    "Indara",
    "Hanxia",
    "Pacifica",
    "Koryo",
    "Auroria",
    "Sarmatia",
    "Danubria",
    "Carpathia",
    "Anatria",
    "Savanna",
    "Amazonia",
    "Ameron",
    "Canadia",
];
#[derive(Serialize)]
pub struct TradeCountry {
    pub name: String,
    pub balance: f64,
    pub volume: f64,
    pub position: (f64, f64),
}
#[derive(Serialize, Clone)]
pub struct TradeFlow {
    pub source: String,
    pub target: String,
    pub value: f64,
    pub direction: String,
}
#[derive(Serialize)]
pub struct TradeMap {
    #[serde(skip_serializing_if="Option::is_none")]
    pub geography:Option<String>,
    pub countries: Vec<TradeCountry>,
    pub options: Vec<(String, String)>,
    pub flows: Vec<TradeFlow>,
    pub code: String,
}
pub fn trade_map(w: &GenesisWorld, code: &str) -> Result<TradeMap, String> {
    let book = &w.finance.opening.countries;
    let mut codes = BTreeSet::new();
    for c in book {
        if let Some(a) = &c.values.activity {
            codes.extend(a.exports.keys().cloned());
            codes.extend(a.imports.keys().cloned());
        }
    }
    let mut options = vec![("ALL".into(), "All Trade".into())];
    for c in codes {
        let name = w
            .finance
            .opening
            .commodities
            .iter()
            .find(|a| a.ticker == c)
            .map(|a| a.asset.name.as_str())
            .or_else(|| {
                w.finance
                    .opening
                    .products
                    .iter()
                    .find(|a| a.code == c)
                    .map(|a| a.asset.name.as_str())
            })
            .unwrap_or(&c);
        options.push((c.clone(), format!("{c} {}", display_text(name))));
    }
    if !options.iter().any(|(c, _)| c == code) {
        return Err("Unbekannte Handelsauswahl.".into());
    }
    let definitions=crate::countries::for_finance(&w.finance);
    let countries = definitions
        .iter()
        .map(|c| {
            let a = book
                .iter()
                .find(|a| a.country == c.name)
                .and_then(|a| a.values.activity.as_ref());
            let exports = a.map_or(0.0, |a| sum(a.exports.values().copied()));
            let imports = a.map_or(0.0, |a| sum(a.imports.values().copied()));
            let position = if let Some(r)=crate::countries::reference(c.name){((r.longitude+180.0)/360.0,(90.0-r.latitude)/180.0)}else{ORBIT
                .iter()
                .position(|n| *n == c.name)
                .map(|i| {
                    let angle = (-96.0 + i as f64 * 18.0).to_radians();
                    (0.5 + 0.45 * angle.cos(), 0.5 + 0.45 * angle.sin())
                })
                .unwrap_or((0.5, 0.5))};
            TradeCountry {
                name: c.name.into(),
                balance: exports - imports,
                volume: exports + imports,
                position,
            }
        })
        .collect();
    let mut flows = vec![];
    if code == "ALL" {
        // Vec retains Python dict insertion order for stable equal-value sorting.
        let mut totals: Vec<(String, String, f64)> = vec![];
        for c in book {
            if let Some(a) = &c.values.activity {
                for (partner, value) in &a.trade_partners.0 {
                    if partner == &c.country {
                        continue;
                    }
                    let (s, t) = if c.country < *partner {
                        (&c.country, partner)
                    } else {
                        (partner, &c.country)
                    };
                    if let Some(row) = totals.iter_mut().find(|(a, b, _)| a == s && b == t) {
                        row.2 += value;
                    } else {
                        totals.push((s.clone(), t.clone(), *value));
                    }
                }
            }
        }
        totals.sort_by(|a, b| b.2.total_cmp(&a.2));
        for (source, target, v) in totals.into_iter().take(32).filter(|r| r.2 > 0.0) {
            flows.push(TradeFlow {
                source,
                target,
                value: v / 2.0,
                direction: "total".into(),
            });
        }
    } else {
        for c in book {
            if let Some(a) = &c.values.activity {
                if a.exports.get(code).copied().unwrap_or(0.0) <= 0.0 {
                    continue;
                }
                if let Some(partners) = a.trade_partner_details.get(code) {
                    for (partner, v) in partners.iter() {
                        if v > &0.0 && partner != c.country {
                            flows.push(TradeFlow {
                                source: c.country.clone(),
                                target: partner.into(),
                                value: *v,
                                direction: "export".into(),
                            });
                        }
                    }
                }
            }
        }
        flows.sort_by(|a, b| b.value.total_cmp(&a.value));
        flows.truncate(32);
    }
    Ok(TradeMap {
        geography:if crate::worldstart::enabled(&w.finance){Some("earth".into())}else{None},
        countries,
        options,
        flows,
        code: code.into(),
    })
}
