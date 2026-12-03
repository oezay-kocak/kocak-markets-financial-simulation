//! Existing V1 player records and insertion-ordered books; no save format.
use serde::{Deserialize, Deserializer, Serialize, Serializer, ser::SerializeMap};
use std::collections::BTreeMap;

#[derive(Clone, Debug)]
pub struct PlayerBook<T>(pub Vec<(String, T)>);
impl<T> Default for PlayerBook<T> {
    fn default() -> Self {
        Self(vec![])
    }
}
impl<T> PlayerBook<T> {
    pub fn get(&self, key: &str) -> Option<&T> {
        self.0.iter().find(|p| p.0 == key).map(|p| &p.1)
    }
    pub fn get_mut(&mut self, key: &str) -> Option<&mut T> {
        self.0.iter_mut().find(|p| p.0 == key).map(|p| &mut p.1)
    }
    pub fn insert(&mut self, key: String, value: T) {
        if let Some(old) = self.get_mut(&key) {
            *old = value;
        } else {
            self.0.push((key, value));
        }
    }
    pub fn remove(&mut self, key: &str) -> Option<T> {
        let i = self.0.iter().position(|p| p.0 == key)?;
        Some(self.0.remove(i).1)
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn iter(&self) -> impl Iterator<Item = (&str, &T)> {
        self.0.iter().map(|(k, v)| (k.as_str(), v))
    }
    pub fn values(&self) -> impl Iterator<Item = &T> {
        self.0.iter().map(|p| &p.1)
    }
}
impl<T: Serialize> Serialize for PlayerBook<T> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut map = s.serialize_map(Some(self.0.len()))?;
        for (k, v) in &self.0 {
            map.serialize_entry(k, v)?;
        }
        map.end()
    }
}
impl<'de, T: Deserialize<'de>> Deserialize<'de> for PlayerBook<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Visitor<T>(std::marker::PhantomData<T>);
        impl<'de, T: Deserialize<'de>> serde::de::Visitor<'de> for Visitor<T> {
            type Value = PlayerBook<T>;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("V1 ordered position map")
            }
            fn visit_map<M: serde::de::MapAccess<'de>>(
                self,
                mut m: M,
            ) -> Result<Self::Value, M::Error> {
                let mut book = PlayerBook::default();
                while let Some((k, v)) = m.next_entry()? {
                    book.insert(k, v);
                }
                Ok(book)
            }
        }
        d.deserialize_map(Visitor(std::marker::PhantomData))
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SpotContract {
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub sovereign_episode:Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instrument_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub underlying: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub underlying_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub option_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strike_price: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strike_moneyness: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tenor_months: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issue_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notional: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contract_scale: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recovery_rate: Option<f64>,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SpotPosition {
    pub stueck: f64,
    pub kaufkurs: f64,
    #[serde(flatten)]
    pub contract: SpotContract,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FuturePosition {
    pub ticker: String,
    pub typ: String,
    pub hebel: u32,
    pub margin: f64,
    pub groesse: f64,
    pub einstiegskurs: f64,
    pub land: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instrument_type: Option<String>,
    // V1 dated contracts retain an explicit null when no monthly tenor exists;
    // ordinary leveraged positions omit the field altogether. Preserve both.
    #[serde(default, deserialize_with = "present_future_tenor", skip_serializing_if = "Option::is_none")]
    pub tenor_months: Option<Option<u32>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<String>,
}
fn present_future_tenor<'de,D:Deserializer<'de>>(d:D)->Result<Option<Option<u32>>,D::Error> {
    Ok(Some(Option::<u32>::deserialize(d)?))
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OwnedBond {
    pub nominal: f64,
    pub zins: f64,
    pub resttage: i64,
    #[serde(default)]
    pub zinstage_zaehler: i64,
    pub land: String,
    pub typ: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ticker: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub startkurs: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub market_price: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub laufzeit_tage: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub initial_resttage: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rating: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub defaulted: Option<bool>,
    #[serde(flatten)]
    pub metadata: BTreeMap<String, serde_json::Value>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum PlayerEvent {
    Dividend {
        ticker: String,
        price: f64,
        rate: f64,
        currency: String,
    },
    CryptoFee {
        ticker: String,
        amount: f64,
        currency: String,
    },
    Delist {
        ticker: String,
        corporate: bool,
    },
}

pub fn cds(kind: &str) -> bool {
    matches!(
        kind,
        "Credit Default Swap" | "Corporate Credit Default Swap"
    )
}
pub fn dated_future(kind: &str) -> bool {
    matches!(
        kind,
        "Commodity Future"
            | "Commodity Spread Future"
            | "FX Forward"
            | "Freight Future"
            | "Inflation Swap"
            | "Input-Cost Spread"
            | "Yield Future"
    )
}
pub fn spot_derivative(kind: &str) -> bool {
    kind == "Option" || cds(kind)
}
