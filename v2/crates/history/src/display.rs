//! One consistent, bounded visible projection of an already completed day.
use crate::{
    analysis::Stamp,
    runtime::ApplicationSession,
    view_cache::{CacheStats, ViewCache},
};
use kocak_engine::{finance_view, investor_view, shell_view, world_start::WorldSummary};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::Arc;
const MAX_FRAME_BYTES: usize = 2 * 1024 * 1024;
fn bounded_json_len(value: &Value, limit: usize) -> Result<Option<usize>,String> {
    static REFERENCE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *REFERENCE.get_or_init(||std::env::var_os("KM_P43_REFERENCE").is_some()) {
        let bytes=serde_json::to_vec(value).map_err(|e|e.to_string())?.len();
        return Ok((bytes<=limit).then_some(bytes));
    }
    struct Counter { bytes: usize, limit: usize, exceeded: bool }
    impl std::io::Write for Counter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            if bytes.len()>self.limit-self.bytes {
                self.exceeded=true;
                return Err(std::io::Error::other("Anzeigegrenze erreicht."));
            }
            self.bytes+=bytes.len();Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {Ok(())}
    }
    let mut counter=Counter {bytes:0,limit,exceeded:false};
    match serde_json::to_writer(&mut counter,value) {
        Ok(())=>Ok(Some(counter.bytes)),
        Err(_) if counter.exceeded=>Ok(None),
        Err(error)=>Err(error.to_string()),
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ViewRequest {
    pub command: String,
    pub args: Value,
}
pub fn validate_requests(id: &str, requests: &[ViewRequest]) -> Result<(), String> {
    if requests.len() > 10
        || serde_json::to_vec(requests)
            .map_err(|e| e.to_string())?
            .len()
            > 64 * 1024
    {
        return Err("Zu großer Anzeigebedarf.".into());
    }
    for r in requests {
        if ![
            "shell_view",
            "financial_markets",
            "financial_market_brief",
            "financial_detail",
            "financial_chart",
            "investor_view",
            "financial_overview",
            "financial_forex",
            "financial_bonds",
            "investor_preview",
            "investor_fx_preview",
        ]
        .contains(&r.command.as_str())
            || r.args.get("worldId").and_then(Value::as_str) != Some(id)
        {
            return Err("Ungültiger Anzeigebedarf.".into());
        }
    }
    Ok(())
}
#[derive(Serialize)]
pub struct ViewEntry {
    pub command: String,
    pub args: Value,
    pub value: Option<Value>,
    pub error: Option<String>,
}
#[derive(Serialize)]
pub struct DayFrame {
    pub version: u32,
    pub revision: String,
    pub world: WorldSummary,
    pub entries: Vec<ViewEntry>,
    pub bytes: usize,
    pub cache: CacheStats,
}
enum Data {
    Ready(Result<Value, String>),
    Chart { source: usize, range: usize },
}
pub struct PreparedDisplay {
    stamp: Stamp,
    revision: String,
    world: WorldSummary,
    entries: Vec<(ViewRequest, Data)>,
    cache: Arc<ViewCache>,
    charts: crate::chart_sources::PreparedCharts,
}
fn text<'a>(v: &'a Value, key: &str) -> Result<&'a str, String> {
    v.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("Anzeigeangabe fehlt: {key}"))
}
fn number(v: &Value, key: &str) -> Result<f64, String> {
    v.get(key)
        .and_then(Value::as_f64)
        .ok_or_else(|| format!("Anzeigeangabe fehlt: {key}"))
}
pub(crate) type DisplayDraft = Vec<(ViewRequest, Option<Result<Value, String>>)>;
pub(crate) fn capture_ready(
    w: &kocak_engine::world_start::GenesisWorld,
    requests: Vec<ViewRequest>,
) -> DisplayDraft {
    requests.into_iter().map(|request| {
        let timer=crate::day_profile::begin();
        let value=if request.command=="financial_chart" { None } else { Some((|| {
                    let a = &request.args;
                    match request.command.as_str() {
                        "shell_view" => {
                            let displayed: Vec<(String, String)> = serde_json::from_value(
                                a.get("displayed").cloned().unwrap_or(json!([])),
                            )
                            .map_err(|e| e.to_string())?;
                            serde_json::to_value(shell_view::view(w, &displayed)?)
                                .map_err(|e| e.to_string())
                        }
                        "financial_markets" => {
                            let r: finance_view::MarketRequest = serde_json::from_value(
                                a.get("request").cloned().ok_or("Marktfilter fehlt.")?,
                            )
                            .map_err(|e| e.to_string())?;
                            serde_json::to_value(finance_view::markets(w, &r))
                                .map_err(|e| e.to_string())
                        }
                        "financial_market_brief" => {
                            let selection = a.get("selection").filter(|v| !v.is_null()).cloned()
                                .map(serde_json::from_value::<finance_view::BriefSelection>).transpose()
                                .map_err(|e| e.to_string())?;
                            serde_json::to_value(finance_view::market_brief(w, selection.as_ref()))
                                .map_err(|e| e.to_string())
                        }
                        "financial_detail" => serde_json::to_value(finance_view::detail(
                            w,
                            text(a, "kind")?,
                            text(a, "ticker")?,
                        )?)
                        .map_err(|e| e.to_string()),
                        "investor_view" => serde_json::to_value(investor_view::snapshot(w))
                            .map_err(|e| e.to_string()),
                        "financial_overview" => Ok(
                            json!({"strengths":finance_view::currency_strengths(w),"portfolio":finance_view::portfolio_extra(w),"labels":finance_view::display_labels()}),
                        ),
                        "financial_forex" => {
                            let r: kocak_engine::forex_view::Request = serde_json::from_value(
                                a.get("request").cloned().ok_or("Devisenfilter fehlt.")?,
                            ).map_err(|e| e.to_string())?;
                            serde_json::to_value(kocak_engine::forex_view::page(w, &r)).map_err(|e|e.to_string())
                        }
                        "financial_bonds" => {
                            let r: finance_view::BondRequest = serde_json::from_value(
                                a.get("request").cloned().ok_or("Anleihefilter fehlt.")?,
                            )
                            .map_err(|e| e.to_string())?;
                            Ok(finance_view::bonds(w, &r))
                        }
                        "investor_preview" => {
                            serde_json::to_value(kocak_engine::investor_trading::preview(
                                w,
                                text(a, "ticker")?,
                                text(a, "side")?,
                                number(a, "quantity")?,
                                a.get("leverage")
                                    .and_then(Value::as_u64)
                                    .and_then(|n| u32::try_from(n).ok())
                                    .ok_or("Hebel fehlt.")?,
                            ))
                            .map_err(|e| e.to_string())
                        }
                        "investor_fx_preview" => {
                            Ok(json!(kocak_engine::investor_trading::exchange_preview(
                                w,
                                text(a, "source")?,
                                text(a, "target")?,
                                number(a, "amount")?
                            )?))
                        }
                        _ => Err("Unbekannte Anzeige.".into()),
                    }
                        })()) };
        if value.is_some() && timer.is_some() { crate::day_profile::end(&format!("display_prepare_{}",request.command),timer); }
        (request,value)
    }).collect()
}
impl ApplicationSession {
    pub fn prepare_display(
        &mut self,
        id: &str,
        requests: Vec<ViewRequest>,
    ) -> Result<PreparedDisplay, String> {
        validate_requests(id, &requests)?;
        self.sync()?;
        let draft = capture_ready(self.investor_world(id)?, requests);
        self.finish_display(id, draft)
    }
    pub fn advance_hour_display(&mut self,id:&str,step:u64,automatic:bool,requests:Vec<ViewRequest>)->Result<PreparedDisplay,String>{
        validate_requests(id,&requests)?;self.advance_hour(id,step,automatic)?;self.prepare_display(id,requests)
    }
    pub fn advance_display(
        &mut self,
        id: &str,
        day: u64,
        automatic: bool,
        requests: Vec<ViewRequest>,
    ) -> Result<PreparedDisplay, String> {
        validate_requests(id, &requests)?;
        let draft = self.advance_with_capture(id, day, automatic, move |world| {
            capture_ready(world, requests)
        })?;
        // All facts are recorded before chart snapshots or a frame can escape.
        self.finish_display(id, draft)
    }

    pub(crate) fn finish_display(&mut self, id: &str, draft: DisplayDraft) -> Result<PreparedDisplay, String> {
        let stamp = self.stamp(id)?;
        let revision = self.view_revision.to_string();
        let world = self.summary().ok_or("Welt fehlt.")?;
        let cache = self
            .history
            .as_ref()
            .ok_or("Historie fehlt.")?
            .view_cache
            .clone();
        let (charts,selections)=crate::chart_sources::PreparedCharts::capture(self,id,&draft);
        let mut entries=Vec::with_capacity(draft.len());
        for ((request,ready),selection) in draft.into_iter().zip(selections) {
            let data=match ready {
                Some(value)=>Data::Ready(value),
                None=>match selection.unwrap() {
                    Ok((source,range))=>Data::Chart{source,range},
                    Err(error)=>Data::Ready(Err(error)),
                }
            };
            entries.push((request,data));
        }
        Ok(PreparedDisplay {
            stamp,
            revision,
            world,
            entries,
            cache,
            charts,
        })
    }
}
impl PreparedDisplay {
    pub fn needs_reader(&self) -> bool { self.charts.needs_reader() }
    /// Number of independently captured chart sources in this bounded packet.
    pub fn chart_source_count(&self) -> usize { self.charts.len() }
    pub fn execute(self) -> Result<DayFrame, String> {
        self.stamp.check()?;
        let mut entries = Vec::with_capacity(self.entries.len());
        let mut bytes = 0;
        let mut charts=self.charts.execute();
        for (request, data) in self.entries {
            let timer = crate::day_profile::begin();
            let value = match data {
                Data::Ready(v) => v,
                Data::Chart{source,range} => charts.take(source,range),
            };
            let (value, error) = match value {
                Ok(v) => {
                    let Some(size)=bounded_json_len(&v,MAX_FRAME_BYTES-bytes)? else {continue;};
                    bytes += size;
                    (Some(v), None)
                }
                Err(e) => (None, Some(e)),
            };
            if timer.is_some() {
                crate::day_profile::end(&format!("display_execute_{}", request.command), timer);
            }
            entries.push(ViewEntry {
                command: request.command,
                args: request.args,
                value,
                error,
            });
        }
        self.stamp.check()?;
        Ok(DayFrame {
            version: 1,
            revision: self.revision,
            world: self.world,
            entries,
            bytes,
            cache: self.cache.stats(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn p43_bounded_packet_size_is_exact_without_a_serialized_copy() {
        let values=vec![json!(null),json!(false),json!("Ω\0\"\\\n🙂"),json!([0.010000000000000002,-0.,1e200]),json!({"a":"x".repeat(128),"b":[null,3]}),json!("x".repeat(MAX_FRAME_BYTES))];
        for value in values {
            let expected=serde_json::to_vec(&value).unwrap().len();
            for limit in [0,1,expected.saturating_sub(1),expected,expected+1,MAX_FRAME_BYTES] {
                assert_eq!(bounded_json_len(&value,limit).unwrap(),if expected<=limit {Some(expected)} else {None});
            }
        }
        // Oversized entries do not consume the remaining budget; a following
        // small result must still be accepted, exactly like the previous path.
        let value=json!({"a":"\n".repeat(MAX_FRAME_BYTES)});
        assert_eq!(bounded_json_len(&value,17).unwrap(),None);
        assert_eq!(bounded_json_len(&json!(17),17).unwrap(),Some(2));
    }
    #[test]
    fn p33_consistent_frame_revision_errors_and_epoch() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap();
        let plan = root.join(std::env::var("KM_STORAGE_PLAN").unwrap());
        let folder = plan.parent().unwrap().join("checks/p33-frame");
        let mut app = ApplicationSession::new(folder, root.join(".cache/duckdb/1.4.4/duckdb.dll"));
        app.start(kocak_engine::world_config::WorldGenerationConfig {
            world_id: "frame".into(),
            ..Default::default()
        })
        .unwrap();
        let ticker = app
            .investor_world("frame")
            .unwrap()
            .finance
            .market
            .companies[0]
            .ticker
            .clone();
        let req = |command: &str, args: Value| ViewRequest {
            command: command.into(),
            args,
        };
        let requests = vec![
            req("shell_view", json!({"worldId":"frame","displayed":[]})),
            req("investor_view", json!({"worldId":"frame"})),
            req(
                "financial_detail",
                json!({"worldId":"frame","kind":"Stock","ticker":ticker}),
            ),
            req(
                "financial_chart",
                json!({"worldId":"frame","kind":"Stock","ticker":ticker,"range":132}),
            ),
        ];
        assert!(
            app.advance_display(
                "frame",
                0,
                false,
                vec![req("investor_view", json!({"worldId":"wrong"}))]
            )
            .is_err()
        );
        assert_eq!(
            app.summary().unwrap().trading_days,
            0,
            "invalid demand must not advance the economy"
        );
        let frame = app
            .advance_display("frame", 0, false, requests.clone())
            .unwrap()
            .execute()
            .unwrap();
        assert_eq!(frame.world.trading_days, 1);
        assert_eq!(frame.version, 1);
        assert_eq!(frame.entries.len(), 4);
        assert!(
            !app.history.as_ref().unwrap().pending().unwrap().is_empty(),
            "facts must be recorded before any prepared frame is returned"
        );
        assert_eq!(
            frame.entries[0].value.as_ref().unwrap(),
            &serde_json::to_value(
                shell_view::view(app.investor_world("frame").unwrap(), &[]).unwrap()
            )
            .unwrap()
        );
        assert_eq!(
            frame.entries[1].value.as_ref().unwrap(),
            &serde_json::to_value(investor_view::snapshot(
                app.investor_world("frame").unwrap()
            ))
            .unwrap()
        );
        let chart = app.financial_chart("frame", "Stock", &ticker, 132).unwrap();
        assert_eq!(
            frame.entries[3].value.as_ref().unwrap(),
            &serde_json::to_value(chart).unwrap()
        );
        let old = app.prepare_display("frame", requests.clone()).unwrap();
        app.investor_order(
            "frame",
            kocak_engine::investor_trading::InvestorOrder::Spot {
                ticker: ticker.clone(),
                side: "BUY".into(),
                quantity: 1.,
            },
        )
        .unwrap();
        let changed = app
            .prepare_display("frame", requests.clone())
            .unwrap()
            .execute()
            .unwrap();
        assert_ne!(changed.revision, frame.revision);
        assert_ne!(changed.entries[1].value, frame.entries[1].value);
        assert_eq!(
            old.execute().unwrap().entries[1].value,
            frame.entries[1].value,
            "captured values stay on their original state"
        );
        let bad = app
            .prepare_display(
                "frame",
                vec![req(
                    "financial_detail",
                    json!({"worldId":"frame","kind":"Stock","ticker":"missing"}),
                )],
            )
            .unwrap()
            .execute()
            .unwrap();
        assert!(bad.entries[0].error.is_some());
        assert_eq!(
            bad.world.trading_days, 1,
            "an unavailable view never replays or loses a day"
        );
        assert!(validate_requests("other", &requests).is_err());
        assert!(validate_requests("frame", &vec![requests[0].clone(); 11]).is_err());
        let old = app.prepare_display("frame", requests).unwrap();
        app.start(kocak_engine::world_config::WorldGenerationConfig {
            world_id: "frame".into(),
            ..Default::default()
        })
        .unwrap();
        assert!(
            old.execute().is_err(),
            "same ID/day replacement invalidates captured frames"
        );
        let mut big = app.prepare_display("frame", vec![]).unwrap();
        big.entries.push((
            req("investor_view", json!({"worldId":"frame"})),
            Data::Ready(Ok(Value::String("x".repeat(MAX_FRAME_BYTES + 1)))),
        ));
        let big = big.execute().unwrap();
        assert!(big.entries.is_empty());
        assert_eq!(
            big.bytes, 0,
            "oversized values fall back to ordinary queries instead of growing the packet"
        );
    }
}
