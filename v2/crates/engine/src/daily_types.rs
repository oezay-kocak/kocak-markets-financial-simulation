//! Live V1 data added only when the original daily/monthly phase creates it.
use serde::{Deserialize, Serialize};
use crate::history_text::HistoryText;

#[derive(Debug, Clone, Serialize)]
#[serde(untagged)]
pub enum PricePoint {
    Legacy((f64, HistoryText, HistoryText)),
    Ohlc((f64, HistoryText, HistoryText, f64, f64, f64)),
}
impl<'de> Deserialize<'de> for PricePoint {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct PointVisitor;
        impl<'de> serde::de::Visitor<'de> for PointVisitor {
            type Value = PricePoint;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("an original three-field or six-field price point")
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut row: A) -> Result<Self::Value,A::Error> {
                use serde::de::Error;
                let close = row.next_element()?.ok_or_else(|| A::Error::invalid_length(0,&self))?;
                let date = row.next_element()?.ok_or_else(|| A::Error::invalid_length(1,&self))?;
                let note = row.next_element()?.ok_or_else(|| A::Error::invalid_length(2,&self))?;
                let Some(open) = row.next_element::<f64>()? else { return Ok(PricePoint::Legacy((close,date,note))); };
                let high = row.next_element()?.ok_or_else(|| A::Error::invalid_length(4,&self))?;
                let low = row.next_element()?.ok_or_else(|| A::Error::invalid_length(5,&self))?;
                if row.next_element::<serde::de::IgnoredAny>()?.is_some() { return Err(A::Error::invalid_length(7,&self)); }
                Ok(PricePoint::Ohlc((close,date,note,open,high,low)))
            }
        }
        // The original JSON sequence is read once, without allocating an
        // untagged-enum buffer and retrying its already known tuple layout.
        deserializer.deserialize_seq(PointVisitor)
    }
}

#[cfg(test)]
mod price_point_tests {
    use super::*;
    #[derive(Serialize,Deserialize)]
    #[serde(untagged)]
    enum Original { Legacy((f64,String,String)), Ohlc((f64,String,String,f64,f64,f64)) }
    #[test]
    fn p22_bounded_price_buffer_preserves_original_append_and_json() {
        assert!(std::mem::size_of::<PricePoint>() < std::mem::size_of::<Original>());
        for limit in [0, 1, 2, 520, 1040] {
            let mut bounded = Vec::new(); let mut original = Vec::new();
            let seed = PricePoint::from((0.010000000000000002, "Ω\0date".into(), "note".into()));
            bounded.push(seed.clone()); original.push(seed);
            for i in 0..1500 {
                let (open, close) = (i as f64 + 1., i as f64 + 1.125);
                let date = format!("day-{i}");
                original.push(PricePoint::from_move(open,close,&date,0.02));
                if original.len() > limit { original.drain(..original.len()-limit); }
                append_price(&mut bounded,open,close,&date,0.02,limit);
                assert_eq!(bounded.len(), original.len());
                if [0,519,520,521,1039,1040,1041,1499].contains(&i) {
                    assert_eq!(serde_json::to_vec(&bounded).unwrap(),serde_json::to_vec(&original).unwrap());
                }
                if limit > 0 { assert!(bounded.capacity() <= limit); }
            }
        }
    }
    #[test]
    fn p20_direct_price_reader_matches_previous_acceptance_and_values() {
        for text in ["[]","[1]","[1,\"date\"]","[1,\"date\",\"\"]","[1,\"date\",\"\",2]","[1,\"date\",\"\",2,3]","[1,\"date\",\"\",2,3,0]","[1,\"date\",\"\",2,3,0,9]","[1,null,\"\"]","[1,\"date\",\"\",null,3,0]","{}","null","[\"1\",\"date\",\"\"]","[-0.0,\"29.02.1992\",\"Ω\\u0000\"]","[0.010000000000000002,\"date\",\"note\",-0.0,1.7976931348623157e308,5e-324]"] {
            let old=serde_json::from_str::<Original>(text);let new=serde_json::from_str::<PricePoint>(text);
            assert_eq!(old.is_ok(),new.is_ok(),"{text}");
            if let (Ok(old),Ok(new))=(old,new) { assert_eq!(serde_json::to_vec(&old).unwrap(),serde_json::to_vec(&new).unwrap(),"{text}"); }
        }
    }
}
impl From<(f64, String, String)> for PricePoint {
    fn from(value: (f64, String, String)) -> Self {
        Self::Legacy((value.0, value.1.into(), value.2.into()))
    }
}
impl PricePoint {
    pub fn close(&self) -> f64 {
        match self {
            Self::Legacy(v) => v.0,
            Self::Ohlc(v) => v.0,
        }
    }
    pub fn date(&self) -> &str {
        match self {
            Self::Legacy(v) => &v.1,
            Self::Ohlc(v) => &v.1,
        }
    }
    pub fn from_move(open: f64, close: f64, date: &str, volatility: f64) -> Self {
        let body = (close - open).abs();
        let base = open.max(close).max(1.0);
        let range = body.max(base * volatility.abs().max(0.0005));
        let high = open.max(close) + range * 0.30;
        let low = open.min(close) - range * 0.24;
        let open = open.max(0.0);
        let close = close.max(0.0);
        Self::Ohlc((
            close,
            date.into(),
            Default::default(),
            open,
            high.max(open).max(close),
            low.min(open).min(close).max(0.0),
        ))
    }
}
pub fn append_price(
    history: &mut Vec<PricePoint>,
    open: f64,
    close: f64,
    date: &str,
    volatility: f64,
    limit: usize,
) {
    if crate::world_clock::active_fraction().is_some(){return;}
    let point = PricePoint::from_move(open, close, date, volatility);
    crate::history_buffer::push(history, point, limit);
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EmaCache {
    pub length: usize,
    pub value: f64,
    pub date: String,
    pub price: f64,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LiveMarket {
    pub fund_flow_pressure: f64,
    pub open_interest_ratio: f64,
    pub positioning_imbalance: f64,
    pub squeeze_pressure: f64,
    pub squeeze_type: String,
    #[serde(skip)]
    pub ema20: Option<EmaCache>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompanyReport {
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub bank_report:Option<crate::banking::BankReport>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capital_return: Option<f64>,
    pub funding_rate: f64,
    pub interest_expense: f64,
    pub interest_coverage: f64,
    pub hedge_benefit: f64,
    pub credit_score: f64,
    pub credit_rating_target: String,
    pub default_probability: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub distress_episodes: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rating_upgrades: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rating_downgrades: Option<u32>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SovereignCredit {
    pub default_probability: f64,
    pub sovereign_credit_score: f64,
    pub sovereign_rating_pressure: f64,
    pub sovereign_rating_target: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CryptoEconomy {
    pub target_market_share: f64,
    pub market_share_change: f64,
    pub network_utilization_change: f64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FundLive {
    #[serde(rename = "_allocation_cash")]
    pub allocation_cash: f64,
    #[serde(rename = "_distribution_yield_month")]
    pub distribution_yield_month: i32,
    #[serde(rename = "_gross_distribution_yield")]
    pub gross_distribution_yield: f64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BondFlow {
    pub fund_flow_pressure: f64,
    pub news_momentum: f64,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DerivativeLive {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bond_market_yield: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub credit_event: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_probability: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_inflation: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fiscal_deficit_ratio: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub forward_rate: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_cost: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub intrinsic_value: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub margin_spread: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price_unit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rate_differential: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spot_rate: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spread: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spread_pressure: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time_value: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub yield_curve_component: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub yield_rate: Option<f64>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Shock {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub target: String,
    pub magnitude: f64,
    pub start_date: String,
    pub duration_days: i64,
    pub decay: String,
    pub source: String,
    pub stacking: String,
}
