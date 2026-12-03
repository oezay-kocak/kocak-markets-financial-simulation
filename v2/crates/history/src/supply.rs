//! Original product_history and latest company-output provider precedence.
use crate::{duck::literal, runtime::ApplicationSession, series::SeriesRequest};
use kocak_engine::{history::SemanticType, supply_view as view};
impl ApplicationSession {
    pub fn supply_detail(&mut self, id: &str, code: &str) -> Result<view::SupplyDetail, String> {
        let w = self.investor_world(id)?;
        if !view::rows(w).iter().any(|r| r.code == code) {
            return Err("Unbekanntes Lieferkettengut.".into());
        }
        let mut series = vec![];
        for metric in ["produced", "demanded"] {
            let request = SeriesRequest {
                table: "product_daily".into(),
                key_column: "code".into(),
                key: code.into(),
                value_column: metric.into(),
                semantic_type: SemanticType::Level,
                from_date: None,
                to_date: None,
                pixel_budget: Some(1200),
            };
            series.push(
                self.history_series(id, &request)?
                    .into_iter()
                    .map(|p| p.value)
                    .collect(),
            );
        }
        let store = self.history.as_ref().ok_or("Historie fehlt.")?;
        let db = store.query_database(&store.manifest, &store.pending()?)?;
        // V1 current company outputs refresh only on reports (or full capture).
        // Query the latest report globally before filtering the selected code.
        let rows=db.query(&format!("SELECT o.ticker,o.code,o.quantity,c.region,c.sector FROM company_output_daily o JOIN company_daily c ON c.ticker=o.ticker AND c.date=(SELECT max(date) FROM company_daily) WHERE o.date=(SELECT max(date) FROM company_output_daily) AND o.role='Produces' AND o.code={} ORDER BY o.ticker,o.code",literal(code)))?;
        let outputs = rows
            .into_iter()
            .map(|r| {
                Ok(view::CompanyOutput {
                    ticker: r[0].as_str().ok_or("Unternehmenskennung fehlt.")?.into(),
                    code: r[1].as_str().ok_or("Güterkennung fehlt.")?.into(),
                    quantity: r[2].as_f64().ok_or("Produktionsmenge fehlt.")?,
                    country: r[3].as_str().ok_or("Unternehmensland fehlt.")?.into(),
                    sector: r[4].as_str().ok_or("Unternehmensbranche fehlt.")?.into(),
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        view::detail(
            self.investor_world(id)?,
            code,
            Some((series.remove(0), series.remove(0))),
            &outputs,
        )
    }
}
