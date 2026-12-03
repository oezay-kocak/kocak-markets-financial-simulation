//! Existing V1 country_history_points and CountryOverview fallback precedence.
use crate::{runtime::ApplicationSession, series::SeriesRequest};
use kocak_engine::{
    country_view::{self, CountryChart, PlotPoint},
    history::{SemanticType, parse_date},
};
impl ApplicationSession {
    pub fn country_charts(
        &mut self,
        id: &str,
        region: &str,
        range: usize,
    ) -> Result<Vec<CountryChart>, String> {
        if ![0, 365, 1825].contains(&range) {
            return Err("Unbekannter V1-Länderzeitraum.".into());
        }
        let w = self.investor_world(id)?;
        country_view::country(w, region)?;
        let from = if range > 0 {
            Some(
                (parse_date(&w.finance.opening.datum)? - chrono::Duration::days(range as i64))
                    .to_string(),
            )
        } else {
            None
        };
        let mut requests = vec![];
        for (key, _, _, _, _, _) in country_view::CHARTS {
            let column = match key {
                "debt_gdp" => "debt_to_gdp",
                "credit" => "credit_growth",
                _ => key,
            };
            let request = SeriesRequest {
                table: "country_daily".into(),
                key_column: "region".into(),
                key: region.into(),
                value_column: column.into(),
                semantic_type: if ["gdp", "population", "trade_balance", "balance_sheet"]
                    .contains(&column)
                {
                    SemanticType::Level
                } else {
                    SemanticType::Rate
                },
                from_date: from.clone(),
                to_date: None,
                pixel_budget: Some(if range == 0 { 1200 } else { range }),
            };
            requests.push(request);
        }
        let series = self.history_series_many(id, &requests)?;
        let mut charts = vec![];
        for ((key, _, _, _, _, _), points) in country_view::CHARTS.into_iter().zip(series) {
            let points = points
                .into_iter()
                .map(|p| PlotPoint {
                    date: p.date,
                    value: p.value,
                })
                .collect();
            let floor=crate::store::history_floor(&self.investor_world(id)?.finance.opening.datum)?.to_string();
            let mut chart=country_view::chart_with_provider(
                self.investor_world(id)?,
                region,
                key,
                range,
                points,
            )?;
            chart.points.retain(|p|parse_date(&p.date).is_ok_and(|d|d.to_string()>=floor));
            charts.push(chart);
        }
        Ok(charts)
    }
}
