//! Original Genesis workforce roots and sparse initial political state.
use crate::{
    finance_opening::FinanceOpening, python_random::PythonRandom, real_state::Workforce,
    world_catalog,
};
use serde_json::{Value, json};
use crate::heterogeneous::{stream,triangular};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

pub fn workforce(finance: &mut FinanceOpening) {
    workforce_on(
        finance,
        chrono::NaiveDate::from_ymd_opt(1990, 1, 1).unwrap(),
        true,
    );
}
pub fn initialize_workforce(finance:&mut FinanceOpening,seed:i64,heterogeneous:bool){
    workforce(finance);
    if heterogeneous {for c in &mut finance.opening.countries{
        let key=|purpose:&str|format!("workforce:1:{seed}:{}:{purpose}",c.country);
        let a=c.values.activity.as_mut().map(|a|a.make_mut()).unwrap();
        a.birth_rate=Some((triangular(&mut stream(&key("births")),0.008,0.016,0.012)*1e7).round_ties_even()/1e7);
        a.death_rate=Some((triangular(&mut stream(&key("deaths")),0.006,0.011,0.0085)*1e7).round_ties_even()/1e7);
    }}
}
pub fn workforce_on(finance:&mut FinanceOpening,date:chrono::NaiveDate,initialize:bool){
    let data=world_catalog::catalog();
    let mut demands:std::collections::HashMap<&str,f64>=Default::default();
    for c in &finance.market.companies{let code=world_catalog::sector_code(&c.asset.branche);
        *demands.entry(&c.asset.land).or_default()+=c.asset.production.production_capacity.max(0.0)*575.0*data.workforce_intensities[&code];}
    let date = date.to_string();
    for country in &mut finance.opening.countries {
        let demand = demands.get(country.country.as_str()).copied().unwrap_or(0.0);
        apply_workforce(country, &date, demand, initialize);
    }
}

pub(crate) fn apply_workforce(country: &mut crate::opening::CountryOpening, date: &str, demand: f64, initialize: bool) {
    let supply = country.values.bevoelkerung * 0.65;
    let shortage = if demand > 0.0 { (1.0 - supply / demand).max(0.0) } else { 0.0 };
    let a = country.values.activity.as_mut().unwrap().make_mut();
    let previous = a.workforce.take();
    let map = |value| BTreeMap::from([("aggregate".into(), value)]);
    a.workforce = Some(Workforce {
        model_version: 2,
        calibration_version: 2,
        shares: map(1.0),
        activated_on: previous.as_ref().map_or("1990-01-01".into(), |w| w.activated_on.clone()),
        provenance: "world_initialization".into(),
        last_aggregation_date: date.into(),
        population_interval_years: previous.as_ref().map_or(0.0, |w| w.population_interval_years),
        population_interval_end: previous.as_ref().and_then(|w| w.population_interval_end.clone()),
        natural_growth: previous.as_ref().map_or(0.0, |w| w.natural_growth),
        economic_population_adjustment: 0.0,
        population_growth_annualized: previous.as_ref().map_or(0.0, |w| w.population_growth_annualized),
        labor_force: supply,
        supply: map(supply),
        demand: map(demand),
        coverage: map(if demand > 0.0 { supply / demand } else { 1.0 }),
        shortage: map(shortage),
        contributions: world_catalog::catalog().workforce_intensities.keys()
            .map(|s| (s.clone(), -0.01 * shortage * shortage)).collect(),
    });
    if initialize || a.birth_rate.is_none() { a.birth_rate = Some(0.012); }
    if initialize || a.death_rate.is_none() { a.death_rate = Some(0.0085); }
}
pub fn advance_population(finance:&mut FinanceOpening,date:chrono::NaiveDate){
    // The month-first owner performs demography exactly once; report-day calls
    // merely see the already-current month, never an extra population bonus.
    crate::households::begin_day(finance,date).expect("validated W05 monthly inputs");
}
fn names(seed: i64, country: &str) -> Vec<String> {
    let digest = Sha256::digest(format!("politics:1:{seed}:{country}:names").as_bytes());
    let mut words: Vec<u32> = digest
        .chunks_exact(4)
        .rev()
        .map(|c| u32::from_be_bytes(c.try_into().unwrap()))
        .collect();
    while words.len() > 1 && words.last() == Some(&0) {
        words.pop();
    }
    let mut rng = PythonRandom::from_words(&words);
    let data = world_catalog::catalog();
    let choices: Vec<String> = data
        .politics_name_words
        .iter()
        .flat_map(|word| {
            data.politics_name_endings
                .iter()
                .map(move |ending| format!("{word} {ending}"))
        })
        .collect();
    // Original random.sample for k=4, n=36 uses the selected-index set branch.
    let mut selected = vec![];
    while selected.len() < 4 {
        let i = rng.randbelow(choices.len() as u32) as usize;
        if !selected.contains(&i) {
            selected.push(i);
        }
    }
    selected.into_iter().map(|i| choices[i].clone()).collect()
}
pub type PoliticsEvent = (String, String, String, String, String);
pub fn politics(finance: &mut FinanceOpening, seed: i64) -> Vec<PoliticsEvent> {
    let mut events = vec![];
    for country in &mut finance.opening.countries {
        let name = &country.country;
        let names = names(seed, name);
        let economic = [-0.6, -0.2, 0.2, 0.6];
        let social = [-0.4, 0.1, -0.1, 0.4];
        let shares = [0.4, 0.3, 0.2, 0.1];
        let parties:Vec<_>=(0..4).map(|i|json!({"id":format!("{name}:p{i}"),"name":names[i],"economic_axis":economic[i],"social_axis":social[i],
            "initial_mandate_share":shares[i],"mandate_share":shares[i],"latest_vote_share":null})).collect();
        // Exact coalition search on the existing four fixed Genesis parties.
        let mut candidates = vec![];
        for subset in 1_u32..16 {
            let ids: Vec<usize> = (0..4).filter(|i| subset & (1 << i) != 0).collect();
            let support = ids.iter().map(|i| shares[*i]).sum::<f64>();
            let axes: Vec<f64> = ids.iter().map(|i| economic[*i]).collect();
            let distance = (axes.iter().copied().fold(f64::NEG_INFINITY, f64::max)
                - axes.iter().copied().fold(f64::INFINITY, f64::min))
                / 2.0;
            if support > 0.5 && distance <= 0.55 {
                candidates.push((distance, ids.len(), -support, ids));
            }
        }
        candidates.sort_by(|a, b| {
            a.0.total_cmp(&b.0)
                .then_with(|| a.1.cmp(&b.1))
                .then_with(|| a.2.total_cmp(&b.2))
                .then_with(|| a.3.cmp(&b.3))
        });
        let ids = &candidates[0].3;
        let total = ids.iter().map(|i| shares[*i]).sum::<f64>();
        let mean = ids.iter().map(|i| economic[*i] * shares[*i]).sum::<f64>() / total;
        let cohesion = if ids.len() > 1 {
            ids.iter()
                .map(|i| (economic[*i] - mean).abs() * shares[*i])
                .sum::<f64>()
                / total
        } else {
            0.0
        };
        let fragmentation =
            ((1.0 / shares.iter().map(|s| s * s).sum::<f64>() - 1.0) / 6.0).clamp(0.0, 1.0);
        let missing = ((0.5 - total) / 0.5).clamp(0.0, 1.0);
        let base = 75.0 + 10.0 * cohesion + 6.0 * fragmentation + 8.0 * missing;
        let structural =
            (base - 10.0 * cohesion - 6.0 * fragmentation - 8.0 * missing).clamp(0.0, 100.0);
        let v = &country.values;
        let obs = json!({"growth":v.bip_prozent,"unemployment":v.arbeitslosigkeit,"inflation":v.inflation});
        let pressure = ((-v.bip_prozent).max(0.0) * 80.0
            + (v.arbeitslosigkeit - 0.08).max(0.0) * 40.0
            + (v.inflation - 0.04).max(0.0) * 40.0)
            .min(12.0);
        let token = format!("1|{seed}|{name}|1|politics_activation|1990-01-01");
        let id = format!("{:x}", Sha256::digest(token.as_bytes()))[..24].to_owned();
        let metadata = json!({"provenance":"world_initialization"});
        let event =
            json!({"id":id,"date":"1990-01-01","type":"politics_activation","metadata":metadata});
        let p = json!({"model_version":1,"calibration_version":1,"system":"parliamentary_democracy","parliamentary_mandate":true,
            "activated_on":"1990-01-01","provenance":"world_initialization","parties":parties,
            "government_ids":ids.iter().map(|i|format!("{name}:p{i}")).collect::<Vec<_>>(),"supporter_ids":[],"executive_id":null,
            "government_status":if ids.len()==1{"single_party_majority"}else{"majority_coalition"},"leadership_axes":[0.0,0.0],
            "base":base,"structural_stability":structural,"political_stability":structural,"stability":(structural-pressure).clamp(0.0,100.0),"macro_pressure":pressure,
            "transition":null,"next_election":"1994-01-01","next_review":null,"last_election":null,"last_review":null,
            "sequence":0,"event_sequence":1,"revision":0,"formation_date":"1990-01-01","last_monthly":null,
            "published_macro":obs,"published_macro_source":"initialization","election_baseline":obs,"latest_result":null,
            "recent_events":[event],"premium":0.0,"premium_revision":0,"premium_enabled":false});
        country.values.activity.as_mut().map(|a|a.make_mut()).unwrap().politics = Some(p);
        events.push((
            "1990-01-01".into(),
            id,
            name.clone(),
            "politics_activation".into(),
            serde_json::to_string(&metadata).unwrap(),
        ));
    }
    events
}
pub fn calendar() -> Value {
    json!({"next_due":"1994-01-01"})
}
