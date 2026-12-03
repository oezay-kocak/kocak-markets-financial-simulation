//! V1 heterogeneous_start.py Day-1 roots. Separate streams never consume market RNG.
use crate::{
    companies, countries::COUNTRIES, python_numeric::sum, python_random::PythonRandom,
    world_catalog,
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
pub fn stream(token: &str) -> PythonRandom {
    let digest = Sha256::digest(token.as_bytes());
    let mut words: Vec<u32> = digest
        .chunks_exact(4)
        .rev()
        .map(|b| u32::from_be_bytes(b.try_into().unwrap()))
        .collect();
    while words.len() > 1 && words.last() == Some(&0) {
        words.pop();
    }
    PythonRandom::from_words(&words)
}
pub fn shuffle<T>(rng: &mut PythonRandom, values: &mut [T]) {
    for i in (1..values.len()).rev() {
        let j = rng.randbelow((i + 1) as u32) as usize;
        values.swap(i, j);
    }
}
pub fn triangular(rng: &mut PythonRandom, low: f64, high: f64, mode: f64) -> f64 {
    let mut u = rng.random();
    let mut c = (mode - low) / (high - low);
    let (mut lo, mut hi) = (low, high);
    if u > c {
        u = 1.0 - u;
        c = 1.0 - c;
        std::mem::swap(&mut lo, &mut hi);
    }
    lo + (hi - lo) * (u * c).sqrt()
}
pub fn bounded_budget(
    weights: &[f64],
    lower: &[i64],
    upper: &[i64],
    total: i64,
) -> Result<Vec<i64>, String> {
    if weights.is_empty()
        || weights.len() != lower.len()
        || weights.len() != upper.len()
        || weights.iter().any(|w| *w <= 0.0 || !w.is_finite())
    {
        return Err("Invalid initialization weights".into());
    }
    if lower.iter().zip(upper).any(|(a, b)| a > b)
        || lower.iter().sum::<i64>() > total
        || upper.iter().sum::<i64>() < total
    {
        return Err("Initialization budget is outside the feasible bands".into());
    }
    let mut low = 0.0;
    let mut high = upper
        .iter()
        .zip(weights)
        .map(|(hi, w)| *hi as f64 / w)
        .fold(0.0_f64, f64::max);
    let amounts = |scale: f64| {
        weights
            .iter()
            .zip(lower)
            .zip(upper)
            .map(|((w, l), h)| (w * scale).clamp(*l as f64, *h as f64))
            .collect::<Vec<_>>()
    };
    for _ in 0..80 {
        let scale = (low + high) / 2.0;
        if sum(amounts(scale)) < (total as f64) {
            low = scale;
        } else {
            high = scale;
        }
    }
    let values = amounts(high);
    let mut result: Vec<i64> = values.iter().map(|v| *v as i64).collect();
    let mut remaining = total - result.iter().sum::<i64>();
    let mut order: Vec<_> = (0..result.len()).collect();
    order.sort_by(|a, b| {
        let a = values[*a] - result[*a] as f64;
        let b = values[*b] - result[*b] as f64;
        if remaining >= 0 {
            b.total_cmp(&a)
        } else {
            a.total_cmp(&b)
        }
    });
    for i in order {
        let change = if remaining >= 0 {
            1.min(remaining).min(upper[i] - result[i])
        } else {
            (-1).max(remaining).max(lower[i] - result[i])
        };
        result[i] += change;
        remaining -= change;
        if remaining == 0 {
            break;
        }
    }
    if remaining != 0 || result.iter().sum::<i64>() != total {
        return Err("Unable to conserve the initialization budget".into());
    }
    Ok(result)
}
#[derive(Debug, Serialize)]
pub struct Roots {
    pub population: BTreeMap<String, i64>,
    pub population_class: BTreeMap<String, String>,
    pub productivity: BTreeMap<String, f64>,
    pub gdp: BTreeMap<String, f64>,
    // Ordered country/sector rows avoid non-string JSON map identities.
    pub company_caps: Vec<(String, String, [i64; 4])>,
    pub company_classes: Vec<(String, String, [String; 4])>,
    pub requested_country_caps: BTreeMap<String, i64>,
    pub country_caps: BTreeMap<String, i64>,
}
impl Roots {
    pub fn cap(&self, c: &str, s: &str, slot: usize) -> f64 {
        self.company_caps
            .iter()
            .find(|(a, b, _)| a == c && b == s)
            .unwrap()
            .2[slot] as f64
    }
}
pub fn generate(seed: i64) -> Result<Roots, String> {
    let countries: Vec<&str> = COUNTRIES.iter().map(|c| c.name).collect();
    let sectors = &companies::catalog().sectors;
    let rng = |purpose: &str| stream(&format!("heterogeneous:1:{seed}:{purpose}"));
    let tiers: Vec<_> = [
        ("Very large", 2, 35_000_000, 50_000_000),
        ("Large", 4, 24_000_000, 35_000_000),
        ("Medium", 7, 15_000_000, 25_000_000),
        ("Small", 5, 8_000_000, 17_000_000),
        ("Very small", 2, 5_000_000, 10_000_000),
    ]
    .into_iter()
    .flat_map(|(n, k, l, h)| std::iter::repeat_n((n, l, h), k))
    .collect();
    let mut pr = rng("population");
    let weights: Vec<_> = tiers
        .iter()
        .map(|(_, l, h)| pr.uniform(*l as f64, *h as f64))
        .collect();
    let mut populations = bounded_budget(
        &weights,
        &tiers.iter().map(|r| r.1).collect::<Vec<_>>(),
        &tiers.iter().map(|r| r.2).collect::<Vec<_>>(),
        400_000_000,
    )?;
    populations.sort_by(|a, b| b.cmp(a));
    let mut placement = countries.clone();
    shuffle(&mut pr, &mut placement);
    let population: BTreeMap<String, i64> = placement
        .iter()
        .zip(&populations)
        .map(|(c, v)| (c.to_string(), *v))
        .collect();
    let population_class = placement
        .iter()
        .zip(&tiers)
        .map(|(c, t)| (c.to_string(), t.0.to_owned()))
        .collect();
    let mut productivity_rng = rng("productivity");
    let mut productivity = BTreeMap::new();
    let mut weights = vec![];
    let mut accepted = false;
    for _ in 0..256 {
        productivity = countries
            .iter()
            .map(|c| (c.to_string(), productivity_rng.uniform(0.70, 1.40)))
            .collect();
        weights = countries
            .iter()
            .map(|c| population[*c] as f64 * productivity[*c])
            .collect();
        let l: Vec<_> = countries.iter().map(|c| population[*c] as f64).collect();
        let lm = sum(l.iter().copied()) / 20.0;
        let rm = sum(weights.iter().copied()) / 20.0;
        let a: Vec<_> = l.iter().map(|v| v - lm).collect();
        let b: Vec<_> = weights.iter().map(|v| v - rm).collect();
        let correlation = sum(a.iter().zip(&b).map(|(a, b)| a * b))
            / (sum(a.iter().map(|x| x * x)) * sum(b.iter().map(|x| x * x))).sqrt();
        let total = sum(weights.iter().copied());
        let min = weights.iter().copied().fold(f64::INFINITY, f64::min) / total;
        let max = weights.iter().copied().fold(0.0, f64::max) / total;
        if min >= 0.010 && (0.10..=0.20).contains(&max) && (0.60..=0.90).contains(&correlation) {
            accepted = true;
            break;
        }
    }
    if !accepted {
        return Err("Unable to satisfy GDP concentration guard".into());
    }
    let units = bounded_budget(
        &weights,
        &[1_000_000_000; 20],
        &[20_000_000_000; 20],
        100_000_000_000,
    )?;
    let mut gdp: BTreeMap<String, f64> = countries
        .iter()
        .zip(units)
        .map(|(c, u)| (c.to_string(), u as f64 / 1_000_000.0))
        .collect();
    gdp.insert(
        countries[19].into(),
        100_000.0 - sum(countries[..19].iter().map(|c| gdp[*c])),
    );
    let structure: Vec<f64> = countries
        .iter()
        .map(|c| {
            let focus = &world_catalog::catalog()
                .country_profiles
                .iter()
                .find(|p| p.country == *c)
                .unwrap()
                .sector_focus;
            sum(focus.iter().map(|(s, _)| {
                let p = companies::catalog().profiles[s];
                p.fcf_margin / p.ps
            }))
        })
        .collect();
    let mut mr = rng("capital_markets");
    let variation: Vec<_> = countries.iter().map(|_| mr.uniform(0.60, 1.50)).collect();
    let st = sum(structure.iter().copied());
    let vt = sum(variation.iter().copied());
    let weights: Vec<_> = countries
        .iter()
        .enumerate()
        .map(|(i, c)| {
            0.65 * gdp[*c] / 100_000.0 + 0.20 * structure[i] / st + 0.15 * variation[i] / vt
        })
        .collect();
    let requested = bounded_budget(
        &weights,
        &[0; 20],
        &[256_000_000_000; 20],
        1_280_000_000_000,
    )?;
    let classes: Vec<_> = [
        ("Mega Cap", 19, 8_000_000_000, 18_000_000_000),
        ("Large Cap", 128, 3_000_000_000, 8_000_000_000),
        ("Upper Mid", 256, 1_300_000_000, 3_000_000_000),
        ("Mid Cap", 384, 600_000_000, 1_500_000_000),
        ("Small Cap", 365, 200_000_000, 800_000_000),
        ("Micro Cap", 128, 80_000_000, 300_000_000),
    ]
    .into_iter()
    .flat_map(|(n, k, l, h)| std::iter::repeat_n((n, l, h), k))
    .collect();
    let mut cr = rng("company_sizes");
    let weights: Vec<_> = classes
        .iter()
        .map(|(_, l, h)| (*h - *l) as f64 * cr.uniform(0.10, 1.0))
        .collect();
    let headroom = bounded_budget(
        &weights,
        &vec![0; 1280],
        &classes.iter().map(|r| r.2 - r.1).collect::<Vec<_>>(),
        1_280_000_000_000 - classes.iter().map(|r| r.1).sum::<i64>(),
    )?;
    let mut items: Vec<_> = classes
        .iter()
        .zip(headroom)
        .map(|((n, l, h), e)| (*n, *l + e, *l, *h))
        .collect();
    items.sort_by(|a, b| b.1.cmp(&a.1));
    let mut buckets = vec![vec![]; 20];
    let mut totals = [0_i64; 20];
    let mut mega = [0; 20];
    for item in items {
        let mut best = None;
        for i in 0..20 {
            if buckets[i].len() < 64
                && (item.0 != "Mega Cap" || mega[i] < 2)
                && best.is_none_or(|b: usize| requested[i] - totals[i] > requested[b] - totals[b])
            {
                best = Some(i);
            }
        }
        let i = best.ok_or("No eligible country")?;
        totals[i] += item.1;
        mega[i] += usize::from(item.0 == "Mega Cap");
        buckets[i].push(item);
    }
    let lower: Vec<_> = buckets
        .iter()
        .map(|b| b.iter().map(|r| r.2).sum())
        .collect();
    let upper: Vec<_> = buckets
        .iter()
        .map(|b| 256_000_000_000_i64.min(b.iter().map(|r| r.3).sum()))
        .collect();
    let amounts = bounded_budget(
        &requested.iter().map(|v| *v as f64).collect::<Vec<_>>(),
        &lower,
        &upper,
        1_280_000_000_000,
    )?;
    let mut caps = vec![];
    let mut labels = vec![];
    let mut placement_rng = rng("sector_placement");
    for (i, c) in countries.iter().enumerate() {
        let b = &buckets[i];
        let values = bounded_budget(
            &b.iter().map(|r| r.1 as f64).collect::<Vec<_>>(),
            &b.iter().map(|r| r.2).collect::<Vec<_>>(),
            &b.iter().map(|r| r.3).collect::<Vec<_>>(),
            amounts[i],
        )?;
        let mut slots: Vec<_> = sectors
            .iter()
            .flat_map(|s| (0..4).map(move |i| (s.as_str(), i)))
            .collect();
        shuffle(&mut placement_rng, &mut slots);
        let focus = &world_catalog::catalog()
            .country_profiles
            .iter()
            .find(|p| p.country == *c)
            .unwrap()
            .sector_focus;
        slots.sort_by_key(|(s, _)| !focus.iter().any(|(f, _)| f == s));
        for s in sectors {
            let positions: Vec<_> = (0..4)
                .map(|slot| {
                    slots
                        .iter()
                        .position(|(sector, k)| *sector == s && *k == slot)
                        .unwrap()
                })
                .collect();
            caps.push((
                c.to_string(),
                s.clone(),
                std::array::from_fn(|k| values[positions[k]]),
            ));
            labels.push((
                c.to_string(),
                s.clone(),
                std::array::from_fn(|k| b[positions[k]].0.to_owned()),
            ));
        }
    }
    Ok(Roots {
        population,
        population_class,
        productivity,
        gdp,
        company_caps: caps,
        company_classes: labels,
        requested_country_caps: countries
            .iter()
            .zip(requested)
            .map(|(c, v)| (c.to_string(), v))
            .collect(),
        country_caps: countries
            .iter()
            .zip(amounts)
            .map(|(c, v)| (c.to_string(), v))
            .collect(),
    })
}
pub fn finalize(f: &mut crate::finance_opening::FinanceOpening) {
    let gdp = sum(f.opening.countries.iter().map(|c| c.values.bip_abs));
    let weighted = |field: fn(&crate::opening::CountryMacro) -> f64| {
        sum(f
            .opening
            .countries
            .iter()
            .map(|c| field(&c.values) * c.values.bip_abs / gdp))
    };
    let rate = weighted(|c| c.zins);
    let growth = weighted(|c| c.bip_prozent);
    let inflation = weighted(|c| c.inflation);
    let unemployment = weighted(|c| c.arbeitslosigkeit);
    let bs = sum(f.opening.countries.iter().map(|c| c.values.balance_sheet));
    let target = |years: f64, fallback: f64| {
        let mut total = 0.0;
        let mut weights = 0.0;
        for b in &f.bonds.bonds {
            let distance = (b.maturity_years - years).abs();
            if b.issuer_type == "Government"
                && b.yield_to_maturity > 0.0
                && b.maturity_years > 0.0
                && distance <= 1.75_f64.max(years * 0.45)
            {
                let weight = 1.0 / (0.35 + distance);
                total += b.yield_to_maturity * weight;
                weights += weight;
            }
        }
        if weights > 0.0 {
            (total / weights).max(0.0)
        } else {
            fallback.max(0.0)
        }
    };
    let y3 = target(3.0, rate + 0.003);
    let y5 = (y3 + 0.0005).max(target(5.0, rate + 0.005));
    let y10 = (y5 + 0.0005).max(target(10.0, rate + 0.010));
    let m = &mut f.opening.global_macro;
    for (k, v) in [
        ("central_bank_balance_sheets", bs),
        ("global_gdp_growth", growth),
        ("global_cpi", inflation),
        ("global_unemployment", unemployment),
        ("avg_3y_yield", y3),
        ("avg_5y_yield", y5),
        ("avg_10y_yield", y10),
        ("yield_curve_3y10y", (y10 - y3).clamp(-0.035, 0.055)),
        ("net_liquidity", m["global_m2"] + bs - m["rrp"] - m["tga"]),
    ] {
        m.insert(k.into(), v);
    }
    crate::world_start::regime(f);
    f.opening.global_macro_history = f
        .opening
        .global_macro
        .iter()
        .map(|(k, v)| (k.clone(), vec![(*v, "01.01.1990".into(), String::new())]))
        .collect();
}
