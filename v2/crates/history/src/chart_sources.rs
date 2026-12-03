//! Call-bound chart sources. No world/result cache survives the display packet.
use crate::{analysis::PreparedFinancial, display::DisplayDraft, runtime::ApplicationSession};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    kind: String,
    ticker: String,
    quantity: Option<String>,
    mode: u8,
}
type Selection = Option<Result<(usize, usize), String>>;
struct Group {
    key: Key,
    ranges: BTreeMap<usize, usize>,
    prepared: Result<PreparedFinancial, String>,
}
pub(crate) struct PreparedCharts(Vec<Group>);
pub(crate) struct ChartResults(Vec<BTreeMap<usize, (usize, Result<Value, String>)>>);

fn parse(args: &Value) -> Result<(Key, usize), String> {
    let text = |key| {
        args.get(key)
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| format!("Anzeigeangabe fehlt: {key}"))
    };
    let kind = text("kind")?;
    let ticker = text("ticker")?;
    let range = args
        .get("range")
        .and_then(Value::as_u64)
        .ok_or("Zeitraum fehlt.")?;
    let range = usize::try_from(range).map_err(|e| e.to_string())?;
    if ![0, 22, 132, 264, 168].contains(&range) {
        return Err("Unbekannter V1-Zeitraum.".into());
    }
    Ok((
        Key {
            kind,
            ticker,
            quantity: args
                .get("quantity")
                .and_then(Value::as_str)
                .map(str::to_owned),
            mode: if range == 0 {
                0
            } else if range == 168 {
                1
            } else {
                2
            },
        },
        range,
    ))
}
impl PreparedCharts {
    pub(crate) fn capture(
        app: &mut ApplicationSession,
        id: &str,
        draft: &DisplayDraft,
    ) -> (Self, Vec<Selection>) {
        let mut groups: Vec<Group> = vec![];
        let mut selections = Vec::with_capacity(draft.len());
        for (request, ready) in draft {
            if ready.is_some() {
                selections.push(None);
                continue;
            }
            let selection = parse(&request.args).map(|(key, range)| {
                let index = groups.iter().position(|g| g.key == key).unwrap_or_else(|| {
                    groups.push(Group {
                        key,
                        ranges: Default::default(),
                        prepared: Err("Chartquelle noch nicht erfasst.".into()),
                    });
                    groups.len() - 1
                });
                *groups[index].ranges.entry(range).or_default() += 1;
                (index, range)
            });
            selections.push(Some(selection));
        }
        for group in &mut groups {
            let range = *group.ranges.keys().next_back().unwrap();
            let timer = crate::day_profile::begin();
            group.prepared = app.prepare_financial_captured(
                id,
                &group.key.kind,
                &group.key.ticker,
                range,
                group.key.quantity.as_deref(),
            );
            crate::day_profile::end("display_prepare_financial_chart", timer);
        }
        (Self(groups), selections)
    }
    pub(crate) fn needs_reader(&self) -> bool {
        self.0.iter().any(|g| g.prepared.is_ok())
    }
    pub(crate) fn len(&self) -> usize {
        self.0.len()
    }
    pub(crate) fn execute(self) -> ChartResults {
        ChartResults(
            self.0
                .into_iter()
                .map(|group| {
                    let ranges: Vec<_> = group.ranges.keys().copied().collect();
                    let mut values = match group.prepared.and_then(|p| p.execute_ranges(&ranges)) {
                        Ok(values) => values,
                        Err(error) => ranges.iter().map(|&r| (r, Err(error.clone()))).collect(),
                    };
                    group
                        .ranges
                        .into_iter()
                        .map(|(range, count)| {
                            (
                                range,
                                (count, values.remove(&range).expect("requested chart range")),
                            )
                        })
                        .collect()
                })
                .collect(),
        )
    }
}
impl ChartResults {
    pub(crate) fn take(&mut self, source: usize, range: usize) -> Result<Value, String> {
        let group = &mut self.0[source];
        let (remaining, result) = group.get_mut(&range).expect("captured chart source");
        *remaining -= 1;
        if *remaining == 0 {
            group.remove(&range).unwrap().1
        } else {
            result.clone()
        }
    }
}
