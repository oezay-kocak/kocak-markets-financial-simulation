//! The three existing V1 crises and their shared availability shocks.
use crate::{daily::add_news, daily_types::Shock, world_start::GenesisWorld};
use chrono::NaiveDate;
use serde_json::json;

pub fn run(world: &mut GenesisWorld, date: NaiveDate) -> bool {
    let mut changed = false;
    if world
        .finance
        .opening
        .status
        .aktives_event
        .as_ref()
        .and_then(|v| v["laender"].as_array())
        .is_some_and(|v| v.iter().any(|v| v == "GD"))
    {
        world.finance.opening.status.aktives_event = None;
        changed = true;
    }
    if let Some(event) = world.finance.opening.status.aktives_event.as_ref() {
        let name = event["name"].as_str().unwrap_or("").to_owned();
        let duration = world.daily.event_duration.get_or_insert(0);
        *duration -= 1;
        if *duration <= 0 {
            add_news(
                world,
                format!(" NEWS: The special event '{name}' has ended."),
                "ZENTRALBANK",
            );
            world.finance.opening.status.aktives_event = None;
            changed = true;
        }
    }
    if world.finance.opening.status.aktives_event.is_some() || world.rng.random() >= 0.008 {
        return changed;
    }
    let countries: Vec<_> = world
        .finance
        .opening
        .countries
        .iter()
        .map(|c| c.country.clone())
        .collect();
    let national = vec![world.rng.choose(&countries).clone()];
    let nd = world.rng.randint(30, 90) as i64;
    let bilateral: Vec<_> = world
        .rng
        .sample_indices(countries.len(), 2)
        .into_iter()
        .map(|i| countries[i].clone())
        .collect();
    let bd = world.rng.randint(60, 120) as i64;
    let energy = vec![world.rng.choose(&countries).clone()];
    let ed = world.rng.randint(45, 90) as i64;
    let selected = world.rng.randbelow(3);
    let (name, kind, countries, duration, drag, text) = match selected {
        0 => (
            "GENERAL STRIKE & CIVIL UNREST",
            "NATIONAL",
            national.clone(),
            nd,
            -0.035,
            format!(
                "Massive general strikes paralyze infrastructure and factories in {}.",
                national[0]
            ),
        ),
        1 => (
            "GEOPOLITICAL CONFLICT",
            "BILATERAL",
            bilateral.clone(),
            bd,
            -0.025,
            format!(
                "Severe geopolitical tensions between {} and {}.",
                bilateral[0], bilateral[1]
            ),
        ),
        _ => (
            "SUPPLY SHORTAGE & EMBARGO",
            "ENERGIE",
            energy.clone(),
            ed,
            -0.020,
            format!("A supply shortage disrupts {}.", energy[0]),
        ),
    };
    world.finance.opening.status.aktives_event =
        Some(json!({"name":name,"laender":countries,"bip_makel":drag,"typ":kind}));
    world.daily.event_duration = Some(duration);
    if kind == "ENERGIE" {
        for code in ["CL", "TTF"] {
            let id = format!("energy-embargo:{} 00:00:00:{code}", date);
            world.economic_shocks.retain(|s| s.id != id);
            world.economic_shocks.push(Shock {
                id,
                kind: "supply".into(),
                target: code.into(),
                magnitude: -0.28,
                start_date: date.to_string(),
                duration_days: duration,
                decay: "linear".into(),
                source: name.into(),
                stacking: "multiplicative".into(),
            });
            if world.economic_shocks.len() > 64 {
                world.economic_shocks.remove(0);
            }
        }
    }
    add_news(
        world,
        format!(" ALERT - BREAKING NEWS: {name}!\n\n{text}"),
        "ROT",
    );
    true
}
pub fn multiplier(shocks: &mut Vec<Shock>, kind: &str, target: &str, date: NaiveDate) -> f64 {
    shocks.retain(|s| {
        (date - NaiveDate::parse_from_str(&s.start_date, "%Y-%m-%d").unwrap()).num_days()
            < s.duration_days + 365
    });
    let mut product = 1.0;
    let mut strongest: Option<f64> = None;
    for shock in shocks.iter() {
        let age =
            (date - NaiveDate::parse_from_str(&shock.start_date, "%Y-%m-%d").unwrap()).num_days();
        if age < 0
            || age >= shock.duration_days
            || shock.kind != kind
            || (shock.target != target && shock.target != "*")
        {
            continue;
        }
        let progress = (age as f64 / (shock.duration_days - 1).max(1) as f64).clamp(0.0, 1.0);
        let remaining = match shock.decay.as_str() {
            "step" => 1.0,
            "exponential" => (1.0 - progress).powi(2),
            _ => 1.0 - progress,
        };
        let factor = (1.0 + shock.magnitude * remaining).max(0.05);
        if shock.stacking == "strongest" {
            if strongest.is_none_or(|s| (factor - 1.0).abs() > (s - 1.0).abs()) {
                strongest = Some(factor);
            }
        } else {
            product *= factor;
        }
    }
    // V1 evaluates this call's retained inputs before bounding the next state.
    let result=(product * strongest.unwrap_or(1.0)).clamp(0.05, 4.0);
    if shocks.len() > 64 { shocks.drain(..shocks.len()-64); }
    result
}
