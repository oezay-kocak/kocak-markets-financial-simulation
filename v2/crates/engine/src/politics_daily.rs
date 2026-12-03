//! Existing, isolated Genesis political streams; no active pricing premium.
#[cfg(test)]
#[path = "p50_edges_tests.rs"]
mod p50_edges_tests;
use crate::{
    daily::{add_news, event_countries},
    opening::CountryMacro,
    python_numeric::sum,
    python_random::PythonRandom,
    world_start::GenesisWorld,
};
use chrono::{Datelike, Duration, NaiveDate};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
fn n(p: &Value, k: &str) -> f64 {
    p[k].as_f64().unwrap_or(0.0)
}
fn snapshot(m: &CountryMacro) -> Value {
    json!({"growth":crate::stable_markets::growth(m),"unemployment":m.arbeitslosigkeit,"inflation":crate::stable_markets::inflation(m)})
}
fn refresh(p: &mut Value, date: NaiveDate, m: &CountryMacro, crisis: bool, monthly: bool) {
    let parties = p["parties"].as_array().unwrap();
    let selected: Vec<_> = parties
        .iter()
        .filter(|a| p["government_ids"].as_array().unwrap().contains(&a["id"]))
        .collect();
    let mut cohesion = 0.0;
    let mut fragmentation = 0.0;
    let mut missing = 0.0;
    if p["parliamentary_mandate"] == true {
        if selected.len() > 1 {
            let total = sum(selected.iter().map(|a| n(a, "mandate_share")));
            let mean = sum(selected
                .iter()
                .map(|a| n(a, "economic_axis") * n(a, "mandate_share")))
                / total;
            cohesion = sum(selected
                .iter()
                .map(|a| (n(a, "economic_axis") - mean).abs() * n(a, "mandate_share")))
                / total;
        }
        fragmentation = ((1.0 / sum(parties.iter().map(|a| n(a, "mandate_share").powi(2))) - 1.0)
            / 6.0)
            .clamp(0.0, 1.0);
        let secured = sum(parties
            .iter()
            .filter(|a| {
                p["government_ids"].as_array().unwrap().contains(&a["id"])
                    || p["supporter_ids"].as_array().unwrap().contains(&a["id"])
            })
            .map(|a| n(a, "mandate_share")));
        missing = ((0.5 - secured) / 0.5).clamp(0.0, 1.0);
    }
    let target =
        (n(p, "base") - 10.0 * cohesion - 6.0 * fragmentation - 8.0 * missing).clamp(0.0, 100.0);
    if monthly {
        p["structural_stability"] =
            json!(n(p, "structural_stability") + 0.25 * (target - n(p, "structural_stability")));
    }
    let mut transition = 0.0;
    if p["transition"].is_object() {
        let t = &p["transition"];
        let start = NaiveDate::parse_from_str(t["start"].as_str().unwrap(), "%Y-%m-%d").unwrap();
        let end = NaiveDate::parse_from_str(t["end"].as_str().unwrap(), "%Y-%m-%d").unwrap();
        transition = n(t, "pressure")
            * ((end - date).num_days() as f64 / (end - start).num_days().max(1) as f64)
                .clamp(0.0, 1.0);
        if date >= end {
            p["transition"] = Value::Null;
        }
    }
    let stability = (n(p, "structural_stability") - transition).clamp(0.0, 100.0);
    let pressure = (((-crate::stable_markets::growth(m)).max(0.0) * 80.0
        + (m.arbeitslosigkeit - 0.08).max(0.0) * 40.0
        + (crate::stable_markets::inflation(m) - 0.04).max(0.0) * 40.0)
        .min(12.0)
        + if crisis { 6.0 } else { 0.0 })
    .min(18.0);
    p["political_stability"] = json!(stability);
    p["macro_pressure"] = json!(pressure);
    p["stability"] = json!((stability - pressure).clamp(0.0, 100.0));
    p["premium"] = json!(0.0);
    p["premium_revision"] = p["revision"].clone();
}
fn event(
    w: &mut GenesisWorld,
    country: &str,
    p: &mut Value,
    date: NaiveDate,
    kind: &str,
    metadata: Value,
    ordered: String,
    news: bool,
) -> Value {
    p["event_sequence"] = json!(p["event_sequence"].as_u64().unwrap() + 1);
    let token = format!(
        "1|{}|{country}|{}|{kind}|{date}",
        w.config.seed, p["event_sequence"]
    );
    let id = format!("{:x}", Sha256::digest(token.as_bytes()))[..24].to_owned();
    let item = json!({"id":id,"date":date.to_string(),"type":kind,"metadata":metadata});
    let recent = p["recent_events"].as_array_mut().unwrap();
    recent.push(item.clone());
    if recent.len() > 32 {
        recent.remove(0);
    }
    w.politics_events
        .push((date.to_string(), id, country.into(), kind.into(), ordered));
    if news {
        add_news(
            w,
            format!(" POLITICS: {country}: {}.", kind.replace('_', " ")),
            "WEISS",
        );
    }
    item
}
fn take(w: &mut GenesisWorld, i: usize) -> Value {
    w.finance.opening.countries[i]
        .values
        .activity
        .as_mut().map(|a|a.make_mut())
        .unwrap()
        .politics
        .take()
        .unwrap()
}
fn put(w: &mut GenesisWorld, i: usize, p: Value) {
    w.finance.opening.countries[i]
        .values
        .activity
        .as_mut().map(|a|a.make_mut())
        .unwrap()
        .politics = Some(p);
}
fn order(w: &GenesisWorld) -> Vec<usize> {
    let mut ids: Vec<_> = (0..w.finance.opening.countries.len()).collect();
    ids.sort_by_key(|i| w.finance.opening.countries[*i].country.clone());
    ids
}
pub fn monthly(w: &mut GenesisWorld, date: NaiveDate) {
    for i in order(w) {
        let mut p = take(w, i);
        if p["last_monthly"]
            .as_str()
            .is_some_and(|d| d[..7] >= date.to_string()[..7])
        {
            put(w, i, p);
            continue;
        }
        let c = &w.finance.opening.countries[i];
        let country = c.country.clone();
        let crisis = event_countries(w.finance.opening.status.aktives_event.as_ref(), &country);
        p["last_monthly"] = json!(date.to_string());
        p["revision"] = json!(p["revision"].as_u64().unwrap() + 1);
        refresh(&mut p, date, &c.values, crisis, true);
        p["published_macro"] = snapshot(&c.values);
        p["published_macro_source"] = json!("production_monthly_report");
        w.daily.politics_months.push(json!([
            date.to_string(),
            country,
            p["political_stability"],
            p["macro_pressure"],
            p["stability"],
            p["premium"],
            p["revision"]
        ]));
        put(w, i, p);
    }
}
pub fn crisis_changed(w: &mut GenesisWorld, date: NaiveDate, previous: Option<&Value>) {
    for i in order(w) {
        let country = w.finance.opening.countries[i].country.clone();
        let crisis = event_countries(w.finance.opening.status.aktives_event.as_ref(), &country);
        if !crisis && !event_countries(previous, &country) {
            continue;
        }
        let mut p = take(w, i);
        p["revision"] = json!(p["revision"].as_u64().unwrap() + 1);
        refresh(
            &mut p,
            date,
            &w.finance.opening.countries[i].values,
            crisis,
            false,
        );
        let pressure = n(&p, "macro_pressure");
        let metadata = json!({"crisis_active":crisis,"macro_pressure":pressure});
        let ordered = format!(
            "{{\"crisis_active\":{crisis},\"macro_pressure\":{}}}",
            serde_json::to_string(&pressure).unwrap()
        );
        event(
            w,
            &country,
            &mut p,
            date,
            "macro_pressure_changed",
            metadata,
            ordered,
            false,
        );
        put(w, i, p);
    }
}
fn form(p: &mut Value) {
    // V1 searches a temporary ID-sorted view; keep the saved party array intact.
    let mut parties:Vec<_> = p["parties"].as_array().unwrap().iter().collect();
    parties.sort_by(|a,b|a["id"].as_str().cmp(&b["id"].as_str()));
    if parties.is_empty() {
        p["government_ids"] = json!([]);
        p["supporter_ids"] = json!([]);
        p["government_status"] = json!("continuity");
        p["executive_id"] = Value::Null;
        return;
    }
    let winner = parties
        .iter()
        .min_by(|a, b| {
            n(b, "mandate_share")
                .total_cmp(&n(a, "mandate_share"))
                .then_with(|| a["id"].as_str().cmp(&b["id"].as_str()))
        })
        .unwrap()["id"]
        .clone();
    if p["system"] == "one_party_state" || p["system"] == "presidential_democracy" {
        let presidential = p["system"] == "presidential_democracy";
        p["government_ids"] = json!([winner]);
        p["supporter_ids"] = json!([]);
        p["government_status"] = json!(if presidential {
            "plurality_executive"
        } else {
            "one_party_government"
        });
        p["executive_id"] = if presidential { winner } else { Value::Null };
        return;
    }
    let executive = if p["system"] == "semi_presidential_democracy" {
        winner
    } else {
        Value::Null
    };
    let previous = p["government_ids"].as_array().unwrap();
    let mut candidates = vec![];
    for mask in 1usize..1 << parties.len() {
        let ids: Vec<_> = (0..parties.len())
            .filter(|i| mask & (1 << i) != 0)
            .collect();
        let low = ids
            .iter()
            .map(|i| n(&parties[*i], "economic_axis"))
            .fold(f64::INFINITY, f64::min);
        let high = ids
            .iter()
            .map(|i| n(&parties[*i], "economic_axis"))
            .fold(f64::NEG_INFINITY, f64::max);
        let distance = (high - low) / 2.0;
        let support = sum(ids.iter().map(|i| n(&parties[*i], "mandate_share")));
        if support > 0.5 && distance <= 0.55 {
            let overlap = ids
                .iter()
                .filter(|i| previous.contains(&parties[**i]["id"]))
                .count();
            candidates.push((distance, ids.len(), -(overlap as i32), -support, ids));
        }
    }
    candidates.sort_by(|a, b| {
        a.0.total_cmp(&b.0)
            .then(a.1.cmp(&b.1))
            .then(a.2.cmp(&b.2))
            .then(a.3.total_cmp(&b.3))
            .then(a.4.cmp(&b.4))
    });
    let (ids, support, status) = if let Some(best) = candidates.first() {
        (
            best.4
                .iter()
                .map(|i| parties[*i]["id"].clone())
                .collect::<Vec<_>>(),
            vec![],
            if best.4.len() == 1 {
                "single_party_majority"
            } else {
                "majority_coalition"
            },
        )
    } else {
        let winner = (0..parties.len())
            .min_by(|a, b| {
                n(&parties[*b], "mandate_share")
                    .total_cmp(&n(&parties[*a], "mandate_share"))
                    .then(a.cmp(b))
            })
            .unwrap();
        let allies: Vec<_> = (0..parties.len())
            .filter(|i| {
                *i != winner
                    && (n(&parties[*i], "economic_axis") - n(&parties[winner], "economic_axis"))
                        .abs()
                        <= 1.30
            })
            .collect();
        let support = sum(allies.iter().map(|i| n(&parties[*i], "mandate_share")))
            + n(&parties[winner], "mandate_share");
        (
            vec![parties[winner]["id"].clone()],
            if support > 0.5 {
                allies.iter().map(|i| parties[*i]["id"].clone()).collect()
            } else {
                vec![]
            },
            if support > 0.5 {
                "supported_minority"
            } else {
                "caretaker"
            },
        )
    };
    p["government_ids"] = json!(ids);
    p["supporter_ids"] = json!(support);
    p["government_status"] = json!(status);
    p["executive_id"] = executive;
}
fn election(w: &mut GenesisWorld, country: &str, p: &mut Value, date: NaiveDate, news: bool) {
    p["sequence"] = json!(p["sequence"].as_u64().unwrap() + 1);
    let old = p["published_macro"].clone();
    let base = p["election_baseline"].clone();
    let stability = n(p, "political_stability");
    let swing = ((n(&old, "growth") - n(&base, "growth")) * 0.5
        - (n(&old, "unemployment") - n(&base, "unemployment")) * 0.4
        - (n(&old, "inflation") - n(&base, "inflation")) * 0.3
        + (stability - 75.0) * 0.0002)
        .clamp(-0.04, 0.04);
    let previous = p["government_ids"].as_array().unwrap().clone();
    p["parties"]
        .as_array_mut()
        .unwrap()
        .sort_by_key(|a| a["id"].as_str().unwrap().to_owned());
    let parties = p["parties"].as_array().unwrap();
    let total = sum(parties
        .iter()
        .filter(|a| previous.contains(&a["id"]))
        .map(|a| n(a, "mandate_share")));
    let opposition = 1.0 - total;
    let mut values = vec![];
    for a in parties {
        let share = n(a, "mandate_share");
        let shift = if previous.contains(&a["id"]) {
            swing * share / total
        } else if opposition > 0.0 {
            -swing * share / opposition
        } else {
            0.0
        };
        let token = format!(
            "politics:1:{}:{country}:election:{}:{}",
            w.config.seed,
            p["sequence"],
            a["id"].as_str().unwrap()
        );
        let digest = Sha256::digest(token.as_bytes());
        let words: Vec<_> = digest
            .chunks_exact(4)
            .rev()
            .map(|b| u32::from_be_bytes(b.try_into().unwrap()))
            .collect();
        let noise = PythonRandom::from_words(&words).uniform(-0.01, 0.01);
        values.push((share + shift + noise).max(0.001));
    }
    let normal = sum(values.iter().copied());
    for v in &mut values {
        *v /= normal;
    }
    let last = values.len() - 1;
    values[last] = 1.0 - sum(values[..last].iter().copied());
    for (a, share) in p["parties"].as_array_mut().unwrap().iter_mut().zip(values) {
        a["mandate_share"] = json!(share);
        a["latest_vote_share"] = json!(share);
    }
    form(p);
    let changed = previous != *p["government_ids"].as_array().unwrap();
    let pressure = if p["government_status"] == "caretaker" {
        6.0
    } else if changed {
        3.0
    } else {
        0.0
    };
    p["transition"] = if pressure > 0.0 {
        json!({"start":date.to_string(),"end":(date+Duration::days(92)).to_string(),"pressure":pressure})
    } else {
        Value::Null
    };
    p["formation_date"] = json!(date.to_string());
    p["last_election"] = json!(date.to_string());
    p["next_election"] = json!(
        date.with_year(
            date.year()
                + if p["system"] == "semi_presidential_democracy" {
                    5
                } else {
                    4
                }
        )
        .unwrap_or_else(|| NaiveDate::from_ymd_opt(
            date.year()
                + if p["system"] == "semi_presidential_democracy" {
                    5
                } else {
                    4
                },
            2,
            28
        )
        .unwrap())
        .to_string()
    );
    let shares: serde_json::Map<_, _> = p["parties"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| {
            (
                a["id"].as_str().unwrap().to_owned(),
                a["latest_vote_share"].clone(),
            )
        })
        .collect();
    let available = p["last_monthly"]
        .as_str()
        .unwrap_or(p["activated_on"].as_str().unwrap());
    let inputs = json!({"published_macro":old,"baseline_macro":base,"political_stability":stability,"government_swing":swing,"macro_available_on":available,"macro_source":p["published_macro_source"]});
    let election_type = if p["system"] == "presidential_democracy" {
        "executive_plurality"
    } else {
        "parliamentary_mandate"
    };
    let result = json!({"sequence":p["sequence"],"election_type":election_type,"shares":shares,"inputs":inputs});
    // Ordered journal text follows the Python construction, independently of JSON map ordering.
    let snap = |v: &Value| {
        format!(
            "{{\"growth\":{},\"unemployment\":{},\"inflation\":{}}}",
            v["growth"], v["unemployment"], v["inflation"]
        )
    };
    let ordered = format!(
        "{{\"sequence\":{},\"election_type\":{},\"shares\":{},\"inputs\":{{\"published_macro\":{},\"baseline_macro\":{},\"political_stability\":{},\"government_swing\":{},\"macro_available_on\":{},\"macro_source\":{}}}}}",
        p["sequence"],
        json!(election_type),
        serde_json::to_string(&shares).unwrap(),
        snap(&old),
        snap(&base),
        serde_json::to_string(&stability).unwrap(),
        serde_json::to_string(&swing).unwrap(),
        json!(available),
        p["published_macro_source"]
    );
    let item = event(
        w,
        country,
        p,
        date,
        "election_result",
        result.clone(),
        ordered,
        news,
    );
    let mut result = result;
    result["id"] = item["id"].clone();
    result["date"] = json!(date.to_string());
    p["latest_result"] = result;
    let status = p["government_status"].as_str().unwrap().to_owned();
    let kind = if status == "caretaker" {
        "formation_pending"
    } else if status == "supported_minority" {
        "minority_government"
    } else if changed {
        "government_formed"
    } else {
        "incumbent_confirmed"
    };
    let metadata = json!({"government_ids":p["government_ids"],"supporter_ids":p["supporter_ids"],"executive_id":p["executive_id"],"status":status});
    let ordered = format!(
        "{{\"government_ids\":{},\"supporter_ids\":{},\"executive_id\":{},\"status\":{}}}",
        p["government_ids"],
        p["supporter_ids"],
        p["executive_id"],
        json!(status)
    );
    event(w, country, p, date, kind, metadata, ordered, news);
    p["election_baseline"] = old;
}
pub fn process_due(w: &mut GenesisWorld, date: NaiveDate) {
    process_due_with_news(w, date, true);
}
pub fn process_due_with_news(w: &mut GenesisWorld, date: NaiveDate, news: bool) {
    for i in order(w) {
        let mut p = take(w, i);
        let country = w.finance.opening.countries[i].country.clone();
        let key = if [
            "absolute_monarchy",
            "one_party_state",
            "authoritarian_republic",
        ]
        .contains(&p["system"].as_str().unwrap_or(""))
        {
            "next_review"
        } else {
            "next_election"
        };
        while p[key]
            .as_str()
            .is_some_and(|d| d <= date.to_string().as_str())
        {
            let due = NaiveDate::parse_from_str(p[key].as_str().unwrap(), "%Y-%m-%d").unwrap();
            if key == "next_election" {
                election(w, &country, &mut p, due, news);
            } else {
                p["sequence"] = json!(p["sequence"].as_u64().unwrap() + 1);
                p["last_review"] = json!(due.to_string());
                p[key] = json!(
                    due.with_year(due.year() + 5)
                        .unwrap_or_else(|| NaiveDate::from_ymd_opt(due.year() + 5, 2, 28).unwrap())
                        .to_string()
                );
                event(
                    w,
                    &country,
                    &mut p,
                    due,
                    "leadership_review",
                    json!({"continuity":true}),
                    "{\"continuity\":true}".into(),
                    news,
                );
            }
            p["revision"] = json!(p["revision"].as_u64().unwrap() + 1);
            let crisis = event_countries(w.finance.opening.status.aktives_event.as_ref(), &country);
            refresh(
                &mut p,
                due,
                &w.finance.opening.countries[i].values,
                crisis,
                false,
            );
        }
        put(w, i, p);
    }
    rebuild_calendar(w);
}
pub fn rebuild_calendar(w: &mut GenesisWorld) {
    let next = w
        .finance
        .opening
        .countries
        .iter()
        .flat_map(|c| {
            c.values
                .activity
                .as_ref()
                .and_then(|a| a.politics.as_ref())
                .into_iter()
                .flat_map(|p| {
                    [p["next_election"].as_str(), p["next_review"].as_str()]
                        .into_iter()
                        .flatten()
                })
        })
        .min();
    w.politics_calendar = json!({"next_due":next});
}
pub fn initialize_heterogeneous(
    finance: &mut crate::finance_opening::FinanceOpening,
    seed: i64,
) -> Vec<crate::society_start::PoliticsEvent> {
    use crate::heterogeneous::stream;
    const SYSTEMS: [(&str, i32, bool); 7] = [
        ("parliamentary_democracy", 4, true),
        ("presidential_democracy", 4, true),
        ("semi_presidential_democracy", 5, true),
        ("constitutional_monarchy", 4, true),
        ("absolute_monarchy", 0, false),
        ("one_party_state", 5, false),
        ("authoritarian_republic", 5, false),
    ];
    let date = NaiveDate::from_ymd_opt(1990, 1, 1).unwrap();
    let mut events = vec![];
    for c in &mut finance.opening.countries {
        let country = &c.country;
        let mut roots = stream(&format!("politics:1:{seed}:{country}:roots"));
        let (system, cycle, competitive) = *roots.choose(&SYSTEMS);
        let count = if competitive {
            roots.randint(2, 7) as usize
        } else if system == "one_party_state" {
            1
        } else {
            0
        };
        let data = crate::world_catalog::catalog();
        let choices: Vec<_> = data
            .politics_name_words
            .iter()
            .flat_map(|w| {
                data.politics_name_endings
                    .iter()
                    .map(move |e| format!("{w} {e}"))
            })
            .collect();
        let mut names_rng = stream(&format!("politics:1:{seed}:{country}:names"));
        let names: Vec<_> = names_rng
            .sample_indices(choices.len(), count)
            .into_iter()
            .map(|i| choices[i].clone())
            .collect();
        let mut shares: Vec<_> = (0..count).map(|_| roots.uniform(0.2, 1.0)).collect();
        if !shares.is_empty() {
            let total = sum(shares.iter().copied());
            for v in &mut shares {
                *v /= total;
            }
            let last = shares.len() - 1;
            shares[last] = 1.0 - sum(shares[..last].iter().copied());
        }
        let parties:Vec<_>=(0..count).map(|i|json!({"id":format!("{country}:p{i}"),"name":names[i],"economic_axis":roots.uniform(-1.0,1.0),"social_axis":roots.uniform(-1.0,1.0),"initial_mandate_share":shares[i],"mandate_share":shares[i],"latest_vote_share":null})).collect();
        let obs = snapshot(&c.values);
        let axes = [roots.uniform(-1.0, 1.0), roots.uniform(-1.0, 1.0)];
        let base = roots.uniform(70.0, 85.0);
        let mut p = json!({"model_version":1,"calibration_version":1,"system":system,"parliamentary_mandate":(["parliamentary_democracy","constitutional_monarchy","semi_presidential_democracy"].contains(&system)),"activated_on":"1990-01-01","provenance":"world_initialization","parties":parties,"government_ids":[],"supporter_ids":[],"executive_id":null,"government_status":"continuity","leadership_axes":axes,"base":base,"structural_stability":75.0,"political_stability":75.0,"stability":75.0,"macro_pressure":0.0,"transition":null,"next_election":null,"next_review":null,"last_election":null,"last_review":null,"sequence":0,"event_sequence":0,"revision":0,"formation_date":"1990-01-01","last_monthly":null,"published_macro":obs,"published_macro_source":"initialization","election_baseline":obs,"latest_result":null,"recent_events":[],"premium":0.0,"premium_revision":0,"premium_enabled":false});
        form(&mut p);
        // Compute the same structural target without taking a monthly step.
        let selected: Vec<_> = p["parties"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|a| p["government_ids"].as_array().unwrap().contains(&a["id"]))
            .collect();
        let mut cohesion = 0.0;
        let mut fragmentation = 0.0;
        let mut missing = 0.0;
        if p["parliamentary_mandate"] == true {
            if selected.len() > 1 {
                let total = sum(selected.iter().map(|a| n(a, "mandate_share")));
                let mean = sum(selected
                    .iter()
                    .map(|a| n(a, "economic_axis") * n(a, "mandate_share")))
                    / total;
                cohesion = sum(selected
                    .iter()
                    .map(|a| (n(a, "economic_axis") - mean).abs() * n(a, "mandate_share")))
                    / total;
            }
            fragmentation = ((1.0 / sum(shares.iter().map(|s| s * s)) - 1.0) / 6.0).clamp(0.0, 1.0);
            let secured = sum(p["parties"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|a| {
                    p["government_ids"].as_array().unwrap().contains(&a["id"])
                        || p["supporter_ids"].as_array().unwrap().contains(&a["id"])
                })
                .map(|a| n(a, "mandate_share")));
            missing = ((0.5 - secured) / 0.5).clamp(0.0, 1.0);
        }
        p["structural_stability"] =
            json!((base - 10.0 * cohesion - 6.0 * fragmentation - 8.0 * missing).clamp(0.0, 100.0));
        if cycle > 0 {
            let due = date.with_year(date.year() + cycle).unwrap();
            let due = date
                + Duration::days(
                    roots.randint(180, 181_u32.max((due - date).num_days() as u32)) as i64,
                );
            p[if competitive {
                "next_election"
            } else {
                "next_review"
            }] = json!(due.to_string());
        }
        refresh(&mut p, date, &c.values, false, false);
        let metadata = json!({"provenance":"world_initialization"});
        let id = format!(
            "{:x}",
            Sha256::digest(
                format!("1|{seed}|{country}|1|politics_activation|1990-01-01").as_bytes()
            )
        )[..24]
            .to_owned();
        p["event_sequence"] = json!(1);
        p["recent_events"] =
            json!([{"id":id,"date":"1990-01-01","type":"politics_activation","metadata":metadata}]);
        c.values.activity.as_mut().map(|a|a.make_mut()).unwrap().politics = Some(p);
        events.push((
            date.to_string(),
            id,
            country.clone(),
            "politics_activation".into(),
            serde_json::to_string(&metadata).unwrap(),
        ));
    }
    events
}
pub fn advance_coarse(w: &mut GenesisWorld, start: NaiveDate, end: NaiveDate, before: &[Value]) {
    use std::collections::BTreeSet;
    let mut dates = BTreeSet::new();
    let mut cursor = start.with_day(15).unwrap();
    if cursor <= start {
        cursor = (start.with_day(28).unwrap() + Duration::days(4))
            .with_day(15)
            .unwrap();
    }
    while cursor <= end {
        dates.insert(cursor);
        cursor = (cursor.with_day(28).unwrap() + Duration::days(4))
            .with_day(15)
            .unwrap();
    }
    for c in &w.finance.opening.countries {
        let p = c
            .values
            .activity
            .as_ref()
            .unwrap()
            .politics
            .as_ref()
            .unwrap();
        for key in ["next_election", "next_review"] {
            if let Some(d) = p[key].as_str() {
                let mut due = NaiveDate::parse_from_str(d, "%Y-%m-%d").unwrap();
                while due <= end {
                    if due > start {
                        dates.insert(due);
                    }
                    let years = if [
                        "semi_presidential_democracy",
                        "one_party_state",
                        "authoritarian_republic",
                    ]
                    .contains(&p["system"].as_str().unwrap())
                    {
                        5
                    } else {
                        4
                    };
                    due = due.with_year(due.year() + years).unwrap_or_else(|| {
                        NaiveDate::from_ymd_opt(due.year() + years, 2, 28).unwrap()
                    });
                }
            }
        }
    }
    let after: Vec<_> = w
        .finance
        .opening
        .countries
        .iter()
        .map(|c| snapshot(&c.values))
        .collect();
    for date in dates {
        let fraction = (date - start).num_days() as f64 / (end - start).num_days().max(1) as f64;
        for (i, c) in w.finance.opening.countries.iter_mut().enumerate() {
            c.values.bip_prozent = n(&before[i], "growth")
                + fraction * (n(&after[i], "growth") - n(&before[i], "growth"));
            c.values.arbeitslosigkeit = n(&before[i], "unemployment")
                + fraction * (n(&after[i], "unemployment") - n(&before[i], "unemployment"));
            c.values.inflation = n(&before[i], "inflation")
                + fraction * (n(&after[i], "inflation") - n(&before[i], "inflation"));
        }
        process_due_with_news(w, date, false);
        if date.day() == 15 {
            monthly(w, date);
            for c in &mut w.finance.opening.countries {
                c.values
                    .activity
                    .as_mut().map(|a|a.make_mut())
                    .unwrap()
                    .politics
                    .as_mut()
                    .unwrap()["published_macro_source"] =
                    json!("coarse_interpolated_monthly_report");
            }
        }
    }
    for (i, c) in w.finance.opening.countries.iter_mut().enumerate() {
        c.values.bip_prozent = n(&after[i], "growth");
        c.values.arbeitslosigkeit = n(&after[i], "unemployment");
        c.values.inflation = n(&after[i], "inflation");
    }
}
