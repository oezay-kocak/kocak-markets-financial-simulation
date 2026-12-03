//! V1 core/news.py normalization and NewsView presentation; no event generation.
use crate::{
    finance_view::{display_text, label},
    world_start::GenesisWorld,
};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::OnceLock,
};
#[derive(Deserialize)]
struct Catalog {
    replacements: Vec<(String, String)>,
    exact: BTreeMap<String, String>,
}
fn catalog() -> &'static Catalog {
    static C: OnceLock<Catalog> = OnceLock::new();
    C.get_or_init(|| {
        serde_json::from_str(include_str!("../data/v1-news-display.json"))
            .expect("V1 news display catalog")
    })
}
pub fn translate(text: &str) -> String {
    let trimmed = text.trim();
    let mut result = catalog()
        .exact
        .get(trimmed)
        .map_or_else(|| trimmed.to_owned(), Clone::clone);
    // Original insertion order matters: broad replacements can overlap phrases.
    for (source, target) in &catalog().replacements {
        result = result.replace(source, target);
    }
    result
        .replace("Policy rate UNCHANGED to", "Policy rate UNCHANGED at")
        .replace("  ", " ")
}
pub fn normalize_category(category: &str) -> String {
    match category.to_uppercase().as_str() {
        "ROT" | "NEGATIVE" | "CRASH" => "Negative".into(),
        "GRUEN" | "POSITIVE" | "KAUF" => "Positive".into(),
        "ZENTRALBANK" | "FED" => "Central Bank".into(),
        "MAKRO" | "GLOBAL" => "Macro".into(),
        "WEISS" => "Neutral".into(),
        _ if category.is_empty() => "Neutral".into(),
        _ => {
            let mut cased = false;
            let mut result = String::new();
            for c in category.chars() {
                if cased {
                    result.extend(c.to_lowercase());
                } else {
                    result.extend(c.to_uppercase());
                }
                cased = c.is_uppercase() || c.is_lowercase();
            }
            result
        }
    }
}
fn has(text: &str, words: &[&str]) -> bool {
    words.iter().any(|word| text.contains(word))
}
pub fn topic(body: &str, category: &str) -> &'static str {
    let text = body.to_uppercase();
    for (words, result) in [
        (
            &["INSOLVENT", "DEFAULTED", "LIQUIDATION", "MARGIN CALL"][..],
            "Solvency",
        ),
        (&["IPO", "NEW COMPANY", "LISTED"][..], "IPO"),
        (
            &["CENTRAL BANK", "POLICY RATE", "BALANCE SHEET", "QE", "QT"][..],
            "Policy",
        ),
        (&["IMPORT", "EXPORT", "TRADE", "PARTNER"][..], "Trade"),
        (
            &["COUNTRY", "REGION", "INFLATION", "GDP", "UNEMP."][..],
            "Country",
        ),
        (
            &["CAPACITY", "BOTTLENECK", "SHORTAGE", "SUPPLY"][..],
            "Capacity",
        ),
        (&["SECTOR", "BRANCHE", "INDUSTRY"][..], "Sector"),
    ] {
        if has(&text, words) {
            return result;
        }
    }
    match category {
        "Central Bank" => "Policy",
        "Macro" => "Country",
        "Positive" | "Negative" => "Market",
        _ => "General",
    }
}
pub fn priority(body: &str, category: &str) -> &'static str {
    let text = body.to_uppercase();
    if has(
        &text,
        &["MARGIN CALL", "LIQUIDATION", "DEFAULTED", "INSOLVENT"],
    ) {
        "Critical"
    } else if has(
        &text,
        &[
            "BREAKING NEWS",
            "ALERT",
            "CRASH",
            "GENERAL STRIKE",
            "SHORTAGE",
            "BOTTLENECK",
            "SUPPLY SHOCK",
            "GEOPOLITICAL",
        ],
    ) {
        "High"
    } else if matches!(category, "Negative" | "Central Bank") {
        "Medium"
    } else {
        "Normal"
    }
}
pub fn impact(body: &str, category: &str) -> &'static str {
    let text = body.to_uppercase();
    match category {
        "Positive" => "Bullish",
        "Negative" => "Bearish",
        "Central Bank" => {
            if has(&text, &["RAISED", "QT"]) {
                "Tightening"
            } else if has(&text, &["CUT", "QE"]) {
                "Easing"
            } else {
                "Policy"
            }
        }
        _ => {
            if has(&text, &["STABILIZING", "RECOVERY", "RECOVERED"]) {
                "Stabilizing"
            } else {
                "Informational"
            }
        }
    }
}
#[derive(Debug, Clone, Serialize)]
pub struct NewsItem {
    pub date: String,
    pub topic: String,
    pub category: String,
    pub headline: String,
    pub body: String,
    pub priority: String,
    pub impact: String,
    pub search_text: String,
    pub tag: String,
    pub color: Option<String>,
    pub topic_color: String,
    pub display_headline: String,
    pub display_body: String,
    pub display_topic: String,
}
pub fn item(date: &str, body: &str, category: &str) -> NewsItem {
    let display_body=display_text(&translate(&crate::presentation_english::message(body)));
    let display_headline=display_body.lines().next().unwrap_or("News").trim().to_owned();
    let body = translate(body);
    let category = normalize_category(category);
    let headline = if body.is_empty() {
        "News"
    } else {
        body.split([
            '\n', '\r', '\x0b', '\x0c', '\x1c', '\x1d', '\x1e', '\u{0085}', '\u{2028}', '\u{2029}',
        ])
        .next()
        .unwrap_or("")
        .trim()
    }
    .to_owned();
    let topic = topic(&body, &category).to_owned();
    let priority = priority(&body, &category).to_owned();
    let impact = impact(&body, &category).to_owned();
    let search_text =
        format!("{date} {topic} {category} {headline} {body} {priority} {impact} {display_headline} {display_body}").to_lowercase();
    let tag = if priority == "Critical" {
        "CRITICAL".into()
    } else if priority == "High" {
        "ALERT".into()
    } else if topic != "General" {
        topic.to_uppercase()
    } else if matches!(impact.as_str(), "Bullish" | "Bearish") {
        "MARKET".into()
    } else {
        "INFO".into()
    };
    let color = if priority == "Critical" {
        Some("#fb7185")
    } else if priority == "High" {
        Some("#f59e0b")
    } else if matches!(impact.as_str(), "Bearish" | "Tightening") {
        Some("#f43f5e")
    } else if matches!(impact.as_str(), "Bullish" | "Easing" | "Stabilizing") {
        Some("#14b8a6")
    } else if matches!(category.as_str(), "Central Bank" | "Macro") {
        Some("#22d3ee")
    } else {
        None
    }
    .map(str::to_owned);
    let topic_color = match topic.as_str() {
        "Solvency" => "#f43f5e",
        "IPO" => "#14b8a6",
        "Policy" => "#22d3ee",
        "Trade" => "#60a5fa",
        "Country" => "#a78bfa",
        "Capacity" => "#f59e0b",
        "Sector" => "#c084fc",
        "Market" => "#e5eef8",
        _ => "#8ea3b8",
    }
    .into();
    NewsItem {
        display_headline,
        display_body,
        display_topic: label(&topic),
        date: date.into(),
        topic,
        category,
        headline,
        body,
        priority,
        impact,
        search_text,
        tag,
        color,
        topic_color,
    }
}
fn date_key(row: &Value) -> chrono::NaiveDateTime {
    let text = row.get(0).and_then(Value::as_str).unwrap_or("");
    if let Some(stamp)=text.strip_suffix(" UTC") {
        if let Ok(at)=chrono::NaiveDateTime::parse_from_str(stamp,"%Y-%m-%d %H:%M") {return at;}
    }
    let key = text.split('.').rev().collect::<Vec<_>>().join("-");
    for format in ["%Y-%m-%d", "%Y%m%d", "%G-W%V-%u", "%GW%V%u"] {
        if let Ok(date) = NaiveDate::parse_from_str(&key, format) {
            if date.format(format).to_string() == key {
                return date.and_hms_opt(0,0,0).unwrap();
            }
        }
    }
    NaiveDate::from_ymd_opt(1, 1, 1).unwrap().and_hms_opt(0,0,0).unwrap()
}
pub fn visible_raw<'a>(world: &'a [Value], player: &'a [Value]) -> Vec<&'a Value> {
    if player.is_empty() {
        return world.iter().collect();
    }
    let mut result: Vec<_> = player.iter().chain(world).collect();
    result.sort_by_key(|r| std::cmp::Reverse(date_key(r)));
    result.truncate(50);
    result
}
#[derive(Serialize)]
pub struct NewsView {
    pub rows: Vec<NewsItem>,
    pub categories: Vec<String>,
    pub kpis: Vec<(String, usize)>,
    pub visible: Vec<usize>,
    pub category: String,
}
pub fn from_raw(
    world: &[Value],
    player: &[Value],
    query: &str,
    category: &str,
    priority: &str,
) -> NewsView {
    let rows: Vec<_> = visible_raw(world, player)
        .into_iter()
        .filter_map(|r| {
            let a = r.as_array()?;
            if a.len() < 3 {
                return None;
            }
            Some(item(
                a[0].as_str().unwrap_or(""),
                a[1].as_str().unwrap_or(""),
                a[2].as_str().unwrap_or(""),
            ))
        })
        .collect();
    let mut categories = vec!["All Categories".to_owned()];
    categories.extend(
        rows.iter()
            .map(|r| r.category.clone())
            .collect::<BTreeSet<_>>(),
    );
    let category = if categories.iter().any(|c| c == category) {
        category
    } else {
        "All Categories"
    };
    let query = query.trim().to_lowercase();
    let visible = rows
        .iter()
        .enumerate()
        .filter(|(_, r)| {
            r.search_text.contains(&query)
                && (category == "All Categories" || r.category == category)
                && (priority == "All Priorities" || r.priority == priority)
        })
        .map(|(i, _)| i)
        .collect();
    let kpis = [
        ("Items", rows.len()),
        (
            "Critical",
            rows.iter().filter(|r| r.priority == "Critical").count(),
        ),
        (
            "High Priority",
            rows.iter().filter(|r| r.priority == "High").count(),
        ),
        (
            "Central Bank",
            rows.iter().filter(|r| r.category == "Central Bank").count(),
        ),
        (
            "Bearish",
            rows.iter().filter(|r| r.impact == "Bearish").count(),
        ),
        (
            "Bullish",
            rows.iter().filter(|r| r.impact == "Bullish").count(),
        ),
    ]
    .into_iter()
    .map(|(k, v)| (k.into(), v))
    .collect();
    NewsView {
        rows,
        categories,
        kpis,
        visible,
        category: category.into(),
    }
}
pub fn overview(w: &GenesisWorld, query: &str, category: &str, priority: &str) -> NewsView {
    from_raw(
        &w.finance.opening.status.news,
        &w.daily.player_news,
        query,
        category,
        priority,
    )
}
