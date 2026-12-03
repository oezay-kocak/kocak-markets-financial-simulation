//! Select fields before serializing their values, including serde-flattened maps.
//! Histories used by supply charts remain; unrelated price/activity histories do not.
use serde::{
    Serialize, Serializer,
    ser::{self, SerializeMap, SerializeStruct},
};
use serde_json::{Map, Value};
const FIELDS: &[&str] = &[
    "active_wallets",
    "active_wallets_change",
    "aenderung",
    "aenderung_change",
    "aktien_anzahl",
    "aktien_anzahl_change",
    "aum",
    "aum_change",
    "average_fee",
    "average_fee_change",
    "bank_deposits",
    "bank_deposits_change",
    "bank_equity",
    "bank_equity_change",
    "bank_loans",
    "bank_loans_change",
    "bank_losses",
    "bank_losses_change",
    "bank_profit",
    "bank_profit_change",
    "bond_allocation",
    "bond_allocation_change",
    "cash_allocation",
    "cash_allocation_change",
    "chain_fees",
    "chain_fees_change",
    "circulating_supply",
    "circulating_supply_change",
    "commodity_allocation",
    "commodity_allocation_change",
    "company_input_history",
    "company_input_history_change",
    "company_output_history",
    "company_output_history_change",
    "confirmation_time",
    "confirmation_time_change",
    "crypto_allocation",
    "crypto_allocation_change",
    "debt",
    "debt_change",
    "debt_to_equity",
    "debt_to_equity_change",
    "demand",
    "demand_change",
    "distribution_yield",
    "distribution_yield_change",
    "dividend_yield",
    "dividend_yield_change",
    "energy_transactions",
    "energy_transactions_change",
    "energy_volume",
    "energy_volume_change",
    "eps",
    "eps_change",
    "equity_allocation",
    "equity_allocation_change",
    "extraction_cost",
    "extraction_cost_change",
    "fcf_margin",
    "fcf_margin_change",
    "fee_change",
    "free_cash_flow",
    "free_cash_flow_change",
    "fund_age_months",
    "fund_age_months_change",
    "fund_flow_pressure",
    "fund_flow_pressure_change",
    "grid_capacity",
    "grid_capacity_change",
    "hashrate",
    "hashrate_change",
    "inflation_rate",
    "inflation_rate_change",
    "instrument_type",
    "instrument_type_change",
    "interest_coverage",
    "interest_coverage_change",
    "inventories",
    "inventories_change",
    "issuer",
    "issuer_change",
    "kurs",
    "kurs_change",
    "land",
    "land_change",
    "leverage",
    "leverage_change",
    "long_interest",
    "long_interest_change",
    "market_cap",
    "market_cap_change",
    "market_share",
    "market_share_change",
    "merchant_adoption",
    "merchant_adoption_change",
    "name",
    "name_change",
    "network_capacity",
    "network_capacity_change",
    "network_utilization",
    "network_utilization_change",
    "open_interest",
    "open_interest_change",
    "output_mix",
    "output_mix_change",
    "performance_1m",
    "performance_1m_change",
    "performance_1y",
    "performance_1y_change",
    "performance_6m",
    "performance_6m_change",
    "performance_all",
    "performance_all_change",
    "price",
    "price_change",
    "price_per_tb",
    "price_per_tb_change",
    "pricing_note",
    "pricing_note_change",
    "production",
    "production_capacity",
    "production_capacity_change",
    "production_change",
    "quarter_capacity",
    "quarter_capacity_change",
    "quarter_cash_flow",
    "quarter_cash_flow_change",
    "quarter_eps",
    "quarter_eps_change",
    "quarter_innovation",
    "quarter_innovation_change",
    "quarter_investment",
    "quarter_investment_change",
    "quarter_profit",
    "quarter_profit_change",
    "quarter_research",
    "quarter_research_change",
    "quarter_revenue",
    "quarter_revenue_change",
    "quarterly_report",
    "quarterly_report_change",
    "rating",
    "rating_change",
    "realised",
    "realised_change",
    "region",
    "region_change",
    "report_status",
    "report_status_change",
    "revenue",
    "revenue_change",
    "revenue_growth",
    "revenue_growth_change",
    "service_code",
    "service_code_change",
    "settlement_speed",
    "settlement_speed_change",
    "short_interest",
    "short_interest_change",
    "smart_meter_nodes",
    "smart_meter_nodes_change",
    "specialization",
    "specialization_change",
    "spread",
    "spread_change",
    "squeeze_pressure",
    "squeeze_pressure_change",
    "storage_capacity",
    "storage_capacity_change",
    "task_type",
    "task_type_change",
    "ticker",
    "ticker_change",
    "total_debt",
    "total_debt_change",
    "tps",
    "tps_change",
    "tracked_index",
    "tracked_index_change",
    "transaction_change",
    "transactions",
    "transactions_change",
    "underlying",
    "underlying_change",
    "underlyings",
    "underlyings_change",
    "use_cases",
    "use_cases_change",
    "used_storage",
    "used_storage_change",
    "wallet_change",
    "yield_rate",
    "yield_rate_change",
    "ziel",
    "ziel_change",
];
pub(crate) fn value<T: Serialize + ?Sized>(value: &T) -> Result<Value, serde_json::Error> {
    value.serialize(Projection)
}
struct Projection;
struct Fields {
    values: Map<String, Value>,
    key: Option<String>,
}
fn unsupported() -> serde_json::Error {
    <serde_json::Error as ser::Error>::custom("Expected a detail object")
}
impl Fields {
    fn entry<T: Serialize + ?Sized>(
        &mut self,
        key: &str,
        value: &T,
    ) -> Result<(), serde_json::Error> {
        if FIELDS.binary_search(&key).is_ok() {
            self.values.insert(key.into(), serde_json::to_value(value)?);
        }
        Ok(())
    }
}
impl SerializeMap for Fields {
    type Ok = Value;
    type Error = serde_json::Error;
    fn serialize_key<T: Serialize + ?Sized>(&mut self, key: &T) -> Result<(), Self::Error> {
        self.key = Some(
            serde_json::to_value(key)?
                .as_str()
                .ok_or_else(unsupported)?
                .into(),
        );
        Ok(())
    }
    fn serialize_value<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Self::Error> {
        let key = self.key.take().ok_or_else(unsupported)?;
        self.entry(&key, value)
    }
    fn serialize_entry<K: Serialize + ?Sized, V: Serialize + ?Sized>(
        &mut self,
        key: &K,
        value: &V,
    ) -> Result<(), Self::Error> {
        self.serialize_key(key)?;
        self.serialize_value(value)
    }
    fn end(self) -> Result<Value, Self::Error> {
        Ok(Value::Object(self.values))
    }
}
impl SerializeStruct for Fields {
    type Ok = Value;
    type Error = serde_json::Error;
    fn serialize_field<T: Serialize + ?Sized>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), Self::Error> {
        self.entry(key, value)
    }
    fn end(self) -> Result<Value, Self::Error> {
        Ok(Value::Object(self.values))
    }
}
macro_rules! scalar { ($($name:ident($ty:ty)),*) => {$(fn $name(self,_v:$ty)->Result<Value,Self::Error>{Err(unsupported())})*}; }
impl Serializer for Projection {
    type Ok = Value;
    type Error = serde_json::Error;
    type SerializeSeq = ser::Impossible<Value, Self::Error>;
    type SerializeTuple = ser::Impossible<Value, Self::Error>;
    type SerializeTupleStruct = ser::Impossible<Value, Self::Error>;
    type SerializeTupleVariant = ser::Impossible<Value, Self::Error>;
    type SerializeMap = Fields;
    type SerializeStruct = Fields;
    type SerializeStructVariant = ser::Impossible<Value, Self::Error>;
    scalar!(
        serialize_bool(bool),
        serialize_i8(i8),
        serialize_i16(i16),
        serialize_i32(i32),
        serialize_i64(i64),
        serialize_i128(i128),
        serialize_u8(u8),
        serialize_u16(u16),
        serialize_u32(u32),
        serialize_u64(u64),
        serialize_u128(u128),
        serialize_f32(f32),
        serialize_f64(f64),
        serialize_char(char),
        serialize_str(&str),
        serialize_bytes(&[u8])
    );
    fn serialize_none(self) -> Result<Value, Self::Error> {
        Err(unsupported())
    }
    fn serialize_unit(self) -> Result<Value, Self::Error> {
        Err(unsupported())
    }
    fn serialize_unit_struct(self, _: &'static str) -> Result<Value, Self::Error> {
        Err(unsupported())
    }
    fn serialize_unit_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
    ) -> Result<Value, Self::Error> {
        Err(unsupported())
    }
    fn serialize_some<T: Serialize + ?Sized>(self, v: &T) -> Result<Value, Self::Error> {
        v.serialize(self)
    }
    fn serialize_newtype_struct<T: Serialize + ?Sized>(
        self,
        _: &'static str,
        v: &T,
    ) -> Result<Value, Self::Error> {
        v.serialize(self)
    }
    fn serialize_newtype_variant<T: Serialize + ?Sized>(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: &T,
    ) -> Result<Value, Self::Error> {
        Err(unsupported())
    }
    fn serialize_seq(self, _: Option<usize>) -> Result<Self::SerializeSeq, Self::Error> {
        Err(unsupported())
    }
    fn serialize_tuple(self, _: usize) -> Result<Self::SerializeTuple, Self::Error> {
        Err(unsupported())
    }
    fn serialize_tuple_struct(
        self,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeTupleStruct, Self::Error> {
        Err(unsupported())
    }
    fn serialize_tuple_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeTupleVariant, Self::Error> {
        Err(unsupported())
    }
    fn serialize_map(self, _: Option<usize>) -> Result<Fields, Self::Error> {
        Ok(Fields {
            values: Map::new(),
            key: None,
        })
    }
    fn serialize_struct(self, _: &'static str, _: usize) -> Result<Fields, Self::Error> {
        self.serialize_map(None)
    }
    fn serialize_struct_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeStructVariant, Self::Error> {
        Err(unsupported())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    struct Never;
    impl Serialize for Never {
        fn serialize<S: Serializer>(&self, _: S) -> Result<S::Ok, S::Error> {
            Err(ser::Error::custom("unused history visited"))
        }
    }
    #[derive(Serialize)]
    struct Plain {
        kurs: f64,
        history: Never,
    }
    #[derive(Serialize)]
    struct Flat {
        name: &'static str,
        #[serde(flatten)]
        fields: Plain,
    }
    #[test]
    fn does_not_visit_unselected_values_in_structs_or_flattened_maps() {
        let v = Flat {
            name: "test",
            fields: Plain {
                kurs: 2.5,
                history: Never,
            },
        };
        assert_eq!(
            value(&v).unwrap(),
            serde_json::json!({"name":"test","kurs":2.5})
        );
        assert!(serde_json::to_value(&v).is_err());
    }
}
