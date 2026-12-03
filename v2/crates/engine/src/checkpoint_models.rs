//! Read-only V1 core/workforce.py, politics.py and checkpoints.py load guards.
use crate::{real_state::CountryActivity, world_start::GenesisWorld};
use chrono::{Datelike, NaiveDate, Weekday};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

type Check = Result<(), String>;
const POOLS: [&str; 1] = ["aggregate"];
fn require(ok: bool, field: &str) -> Check {
    if ok { Ok(()) } else { Err(format!("Ungültiges V1-Ländermodell: {field}.")) }
}
fn malformed() -> String { "Unvollständiges V1-Politikmodell.".into() }
fn get<'a>(v: &'a Value, key: &str) -> Result<&'a Value, String> { v.get(key).ok_or_else(malformed) }
fn text(v: &Value) -> Result<&str, String> { v.as_str().ok_or_else(malformed) }
fn array(v: &Value) -> Result<&Vec<Value>, String> { v.as_array().ok_or_else(malformed) }
fn number(v: &Value) -> Result<f64, String> { v.as_f64().filter(|v|v.is_finite()).ok_or_else(malformed) }
fn range(v: &Value, low: f64, high: f64) -> Check { require((low..=high).contains(&number(v)?), "Zahlenbereich") }
// Python equality accepts numeric equality (including bool) where V1 does not
// explicitly require a number type. Other numeric guards above reject bool.
fn equal_number(v: &Value, n: f64) -> bool {
    v.as_f64().or_else(||v.as_bool().map(|b|if b {1.0}else{0.0})) == Some(n)
}
fn equal_numeric(a: &Value, b: &Value) -> bool {
    a == b || a.as_f64().is_some_and(|n|equal_number(b,n))
        || b.as_f64().is_some_and(|n|equal_number(a,n))
}

// date.fromisoformat accepts extended/basic calendar and ISO-week dates.
fn date(s: &str) -> Result<NaiveDate, String> {
    let invalid = || "Ungültiges Datum im V1-Ländermodell.".to_string();
    let digits = |v: &str| -> Option<u32> {
        if v.bytes().all(|b| b.is_ascii_digit()) { v.parse().ok() } else { None }
    };
    let d = if s.is_ascii() && s.len() >= 7 {
        let year = digits(&s[..4]).filter(|y|(1..=9999).contains(y));
        year.and_then(|y| {
            if (s.len()==10 && &s[4..5]=="-" && &s[7..8]=="-") || s.len()==8 && !s.contains('W') {
                let (m,d)=if s.len()==10 {(&s[5..7],&s[8..10])}else{(&s[4..6],&s[6..8])};
                NaiveDate::from_ymd_opt(y as i32,digits(m)?,digits(d)?)
            } else {
                let (w,d)=match s.len() {
                    7 if &s[4..5]=="W" => (&s[5..7],"1"),
                    8 if &s[4..5]=="W" => (&s[5..7],&s[7..8]),
                    8 if &s[4..6]=="-W" => (&s[6..8],"1"),
                    10 if &s[4..6]=="-W" && &s[8..9]=="-" => (&s[6..8],&s[9..10]),
                    _=>return None,
                };
                let weekday=match digits(d)? {1=>Weekday::Mon,2=>Weekday::Tue,3=>Weekday::Wed,4=>Weekday::Thu,5=>Weekday::Fri,6=>Weekday::Sat,7=>Weekday::Sun,_=>return None};
                NaiveDate::from_isoywd_opt(y as i32,digits(w)?,weekday)
            }
        })
    } else { None };
    d.filter(|d|(1..=9999).contains(&d.year())).ok_or_else(invalid)
}
fn value_date(v: &Value) -> Result<NaiveDate, String> { date(text(v)?) }
fn normalized(values: impl Iterator<Item=f64>) -> Check {
    require((crate::python_numeric::sum(values)-1.0).abs()<=1e-14,"Anteilsumme")
}
fn pool_keys(m: &BTreeMap<String,f64>) -> bool { m.len()==1 && POOLS.iter().all(|k|m.contains_key(*k)) }

fn workforce(a: &CountryActivity) -> Check {
    if a.workforce.is_none() && a.birth_rate.is_none() && a.death_rate.is_none() { return Ok(()); }
    let w=a.workforce.as_ref().ok_or_else(||"Fehlendes V1-Arbeitskräftemodell.".to_string())?;
    require(w.model_version==2 && w.calibration_version==2,"Arbeitskräfteversion")?;
    require(pool_keys(&w.shares) && w.shares.values().all(|v|v.is_finite() && (0.0..=1.0).contains(v)),"Poolanteile")?;
    normalized(w.shares.values().copied())?;
    for rate in [a.birth_rate,a.death_rate] { require(rate.is_some_and(|v|v.is_finite() && (0.0..1.0).contains(&v)),"Geburten-/Sterberate")?; }
    date(&w.last_aggregation_date)?; date(&w.activated_on)?;
    require(matches!(w.provenance.as_str(),"world_initialization"|"legacy_activation"),"Arbeitskräfteherkunft")?;
    require(w.population_interval_years.is_finite() && w.population_interval_years>=0.0,"Bevölkerungsintervall")?;
    if w.population_interval_years>0.0 { date(w.population_interval_end.as_deref().ok_or_else(||"Fehlendes Intervallende.".to_string())?)?; }
    else { require(w.population_interval_end.is_none(),"Unbeobachtetes Intervall")?; }
    require([w.natural_growth,w.economic_population_adjustment,w.population_growth_annualized,w.labor_force].iter().all(|v|v.is_finite()),"Arbeitskräftewerte")?;
    for (field,m) in [("supply",&w.supply),("demand",&w.demand),("coverage",&w.coverage),("shortage",&w.shortage)] {
        require(pool_keys(m) && m.values().all(|v|v.is_finite() && *v>=0.0 && (field!="shortage" || *v<=1.0)),field)?;
    }
    let sectors=&crate::world_catalog::catalog().workforce_intensities;
    require(w.contributions.len()==sectors.len() && sectors.keys().all(|s|w.contributions.contains_key(s))
        && w.contributions.values().all(|v|v.is_finite() && (-0.01..=0.0).contains(v)),"Eingefrorene Branchenbeiträge")
}

fn politics(p: &Value, as_of: NaiveDate, country: &str) -> Check {
    let parties=array(get(p,"parties")?)?;
    let government=array(get(p,"government_ids")?)?;
    let supporters=array(get(p,"supporter_ids")?)?;
    let events=array(get(p,"recent_events")?)?;
    let transition=get(p,"transition")?;
    require(transition.is_null() || transition.is_object(),"Übergangstyp")?;
    let system=text(get(p,"system")?)?;
    let competitive=matches!(system,"parliamentary_democracy"|"presidential_democracy"|"semi_presidential_democracy"|"constitutional_monarchy");
    require(equal_number(get(p,"model_version")?,1.0) && equal_number(get(p,"calibration_version")?,1.0)
        && (competitive || matches!(system,"absolute_monarchy"|"one_party_state"|"authoritarian_republic")),"Politikversion/System")?;
    let ids=parties.iter().map(|a|text(get(a,"id")?)).collect::<Result<BTreeSet<_>,_>>()?;
    let names=parties.iter().map(|a|text(get(a,"name")?)).collect::<Result<BTreeSet<_>,_>>()?;
    require(ids.len()==parties.len() && names.len()==parties.len()
        && if competitive {(2..=7).contains(&parties.len())}else{parties.len()==usize::from(system=="one_party_state")},"Parteibestand")?;
    let mut suffixes=BTreeSet::new();
    for id in &ids {
        let (namespace,suffix)=id.rsplit_once(":p").ok_or_else(malformed)?;
        require(namespace==country && !namespace.is_empty(),"Parteiland")?;
        suffixes.insert(suffix.to_string());
    }
    require(suffixes==(0..parties.len()).map(|n|n.to_string()).collect(),"Stabile Parteikennungen")?;
    let refs=|group:&Vec<Value>|->Result<BTreeSet<String>,String> {
        let s=group.iter().map(|v|text(v).map(str::to_owned)).collect::<Result<BTreeSet<_>,_>>()?;
        require(s.len()==group.len() && s.iter().all(|id|ids.contains(id.as_str())),"Regierungsreferenzen")?; Ok(s)
    };
    let government=refs(government)?; let supporters=refs(supporters)?;
    let executive=get(p,"executive_id")?;
    require(government.is_disjoint(&supporters) && (executive.is_null() || ids.contains(text(executive)?)),"Exekutiv-/Unterstützerreferenzen")?;
    let parliamentary=matches!(system,"parliamentary_democracy"|"constitutional_monarchy"|"semi_presidential_democracy");
    require(get(p,"parliamentary_mandate")?.as_bool()==Some(parliamentary),"Parlamentsmandat")?;
    require(get(p,"premium_enabled")?.as_bool()==Some(false) && equal_number(get(p,"premium")?,0.0),"Deaktivierte Politikprämie")?;
    for key in ["base","structural_stability","political_stability","stability","macro_pressure"] { range(get(p,key)?,0.0,100.0)?; }
    for key in ["sequence","event_sequence","revision","premium_revision"] { require(get(p,key)?.as_u64().is_some(),"Politische Sequenz")?; }
    let activated=value_date(get(p,"activated_on")?)?;
    require(activated<=as_of,"Politische Aktivierung in Zukunft")?;
    require(matches!(text(get(p,"provenance")?)?,"world_initialization"|"legacy_activation"),"Politikherkunft")?;
    for key in ["formation_date","next_election","next_review","last_election","last_review","last_monthly"] {
        let v=get(p,key)?;
        if !v.is_null() {
            let d=value_date(v)?;
            require(d>=activated && if key.starts_with("next_") {d>=as_of}else{d<=as_of},"Politischer Kalender")?;
        }
    }
    let next_election=get(p,"next_election")?; let next_review=get(p,"next_review")?;
    require(competitive != next_election.is_null() && (!competitive || next_review.is_null()),"Wahlkalender")?;
    require(system!="absolute_monarchy" || next_review.is_null(),"Monarchiekalender")?;
    require(!matches!(system,"one_party_state"|"authoritarian_republic") || !next_review.is_null(),"Führungsprüfung")?;
    for (key,last) in [("next_election","last_election"),("next_review","last_review")] {
        let next=get(p,key)?; let last=get(p,last)?;
        if !next.is_null() { require(value_date(next)?>activated && (last.is_null() || text(next)?>text(last)?),"Politische Amtszeit")?; }
    }
    require(matches!(text(get(p,"government_status")?)?,"continuity"|"one_party_government"|"plurality_executive"|"single_party_majority"|"majority_coalition"|"supported_minority"|"caretaker"),"Regierungsstatus")?;
    let axes=array(get(p,"leadership_axes")?)?; require(axes.len()==2,"Führungsachsen")?;
    for axis in axes { range(axis,-1.0,1.0)?; }
    for key in ["published_macro","election_baseline"] {
        let snapshot=get(p,key)?.as_object().ok_or_else(malformed)?;
        require(snapshot.len()==3 && ["growth","unemployment","inflation"].iter().all(|k|snapshot.contains_key(*k)),"Politische Makroprovenienz")?;
        for v in snapshot.values() { number(v)?; }
    }
    for a in parties {
        require(!text(get(a,"id")?)?.is_empty() && !text(get(a,"name")?)?.is_empty(),"Parteiidentität")?;
        for key in ["economic_axis","social_axis"] { range(get(a,key)?,-1.0,1.0)?; }
        for key in ["initial_mandate_share","mandate_share"] { let n=number(get(a,key)?)?; require(n>0.0 && n<=1.0,"Mandatsanteil")?; }
        let vote=get(a,"latest_vote_share")?;
        if !vote.is_null() { let n=number(vote)?; require(competitive && n>0.0 && n<=1.0,"Wahlanteil")?; }
    }
    for key in ["mandate_share","initial_mandate_share"] {
        if !parties.is_empty() { normalized(parties.iter().map(|a|a[key].as_f64().unwrap()))?; }
    }
    let result=get(p,"latest_result")?;
    if !result.is_null() {
        let shares=get(result,"shares")?.as_object().ok_or_else(malformed)?;
        require(competitive && get(result,"date")?==get(p,"last_election")? && shares.keys().map(String::as_str).collect::<BTreeSet<_>>()==ids,"Wahlergebnis")?;
        let result_date=value_date(get(result,"date")?)?;
        let available=value_date(get(get(result,"inputs")?,"macro_available_on")?)?;
        require(activated<=available && available<=result_date && equal_numeric(get(result,"sequence")?,get(p,"sequence")?) && get(p,"sequence")?.as_u64().unwrap()>0,"Wahlprovenienz")?;
        require(text(get(result,"id")?)?.chars().count()==24,"Wahlidentität")?;
        for a in parties {
            let vote=get(a,"latest_vote_share")?;
            require(equal_numeric(&shares[text(get(a,"id")?)?],vote) && equal_numeric(get(a,"mandate_share")?,vote),"Unverändertes Wahlergebnis")?;
        }
        normalized(shares.values().map(number).collect::<Result<Vec<_>,_>>()?.into_iter())?;
    } else { require(get(p,"last_election")?.is_null() && parties.iter().all(|a|a["latest_vote_share"].is_null()),"Erfundene vergangene Wahl")?; }
    if transition.as_object().is_some_and(|m|!m.is_empty()) {
        require(get(transition,"start")?==get(p,"formation_date")? && value_date(get(transition,"start")?)?>=activated && value_date(get(transition,"end")?)?>value_date(get(transition,"start")?)?,"Politischer Übergang")?;
        range(get(transition,"pressure")?,0.0,8.0)?;
    }
    let mut event_ids=BTreeSet::new(); require(events.len()<=32,"Ereignisgrenze")?;
    for e in events {
        let id=text(get(e,"id")?)?; let d=value_date(get(e,"date")?)?;
        require(event_ids.insert(id) && id.chars().count()==24 && d>=activated && d<=as_of && get(e,"metadata")?.is_object(),"Politisches Ereignis")?;
    }
    Ok(())
}

pub(super) fn validate(w: &GenesisWorld, as_of: NaiveDate) -> Check {
    crate::households::validate_at(&w.finance,as_of)?;
    crate::banking::validate(w,as_of)?;
    crate::world_clock::validate(w)?;
    crate::releases::validate(w)?;
    crate::prices::validate(w)?;
    crate::regional_supply::validate(w)?;
    crate::funded_companies::validate(w)?;
    crate::company_sales::validate(w)?;
    crate::demand_planning::validate(w)?;
    crate::property::validate(w)?;
    crate::mergers::validate(w)?;
    crate::resources::validate(w)?;
    crate::energy::validate(w)?;
    crate::financial_distress::validate(w)?;
    crate::sovereign::validate(w)?;
    crate::bank_resolution::validate(w)?;
    crate::fiscal_policy::validate(w)?;
    crate::aggregate_activity::validate(w)?;
    let mut due: Option<&str>=None;
    for c in &w.finance.opening.countries {
        let a=c.values.activity.as_ref().ok_or_else(malformed)?;
        // Both Rust checkpoint formats originate after complete world startup.
        // V1's absence branch belongs to older Python saves, not these formats.
        // Reject before history takeover/summary can dereference missing models.
        require(a.workforce.is_some() && a.politics.is_some(),"Unvollständige Modelle im Rust-Spielstand")?;
        workforce(a).map_err(|e|format!("{}: {e}",c.country))?;
        if let Some(p)=&a.politics {
            politics(p,as_of,&c.country).map_err(|e|format!("{}: {e}",c.country))?;
            for key in ["next_election","next_review"] {
                if let Some(s)=p[key].as_str() { if due.is_none_or(|old|s<old) {due=Some(s);} }
            }
        }
    }
    require(w.politics_calendar==serde_json::json!({"next_due":due}),"Globaler Politikkalender")
}

#[cfg(test)]
#[path = "checkpoint_models_tests.rs"]
mod tests;
