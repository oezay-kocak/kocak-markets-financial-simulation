//! Verbatim V1 country registry from core/countries.py.
use serde::Serialize;

#[derive(Debug, serde::Deserialize)]
pub struct CountryReference {
    pub iso: String, pub name: String, pub currency_name: String,
    pub symbol: String, pub code: String, pub style: String,
    pub fictional_currency: bool, pub reference_population: f64,
    pub land_area: f64, pub latitude: f64, pub longitude: f64, pub coastal: bool,
}
pub const REAL_COUNTRY_COUNT: usize = 170;
pub fn real_countries() -> &'static [CountryReference] {
    static DATA: std::sync::OnceLock<Vec<CountryReference>> = std::sync::OnceLock::new();
    DATA.get_or_init(|| {
        let countries: Vec<CountryReference> = serde_json::from_str(include_str!("../data/w01-countries.json")).expect("Pinned simulation country catalogue");
        assert_eq!(countries.len(), REAL_COUNTRY_COUNT, "Simulation country catalogue size");
        countries
    })
}
pub fn reference(name: &str) -> Option<&'static CountryReference> {
    if w04_reference(){return real_countries().iter().find(|c|c.name==name);}
    reference_index(name).map(|i|&real_countries()[i])
}
pub(crate) fn w04_reference()->bool{
    static VALUE:std::sync::OnceLock<bool>=std::sync::OnceLock::new();
    *VALUE.get_or_init(||std::env::var_os("KM_W04_REFERENCE").is_some())
}
pub(crate) fn reference_index(name:&str)->Option<usize>{
    static INDEX:std::sync::OnceLock<std::collections::HashMap<&'static str,usize>>=std::sync::OnceLock::new();
    INDEX.get_or_init(||{
        let mut index=std::collections::HashMap::new();
        for (i,c) in real_countries().iter().enumerate(){index.entry(c.name.as_str()).or_insert(i);}
        index
    }).get(name).copied()
}
pub fn definition(name: &str) -> Option<CountryDefinition> {
    COUNTRIES.iter().find(|c|c.name==name).copied().or_else(||reference(name).map(|r|CountryDefinition {
        name:&r.name,currency_name:&r.currency_name,symbol:&r.symbol,code:&r.code,style:&r.style,
    }))
}
pub fn definitions(version:u32) -> Vec<CountryDefinition> {
    if version==0 {COUNTRIES.to_vec()} else {real_countries().iter().map(|r|definition(&r.name).unwrap()).collect()}
}
pub fn for_finance(f:&crate::finance_opening::FinanceOpening)->Vec<CountryDefinition> {
    f.opening.countries.iter().filter_map(|c|definition(&c.country)).collect()
}
pub fn for_market(m:&crate::market_opening::MarketOpening)->Vec<CountryDefinition> {
    m.indices.iter().filter(|i|i.asset.index_type=="Country").filter_map(|i|definition(&i.asset.land)).collect()
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct CountryDefinition {
    pub name: &'static str,
    pub currency_name: &'static str,
    pub symbol: &'static str,
    pub code: &'static str,
    pub style: &'static str,
}

pub const RESERVE_CURRENCY: &str = "GD";
pub const RESERVE_CURRENCY_CODE: &str = "GLD";
pub const RESERVE_CURRENCY_SYMBOL: &str = "GD";
pub const COUNTRIES: [CountryDefinition; 20] = [
    CountryDefinition {
        name: "Ameron",
        currency_name: "Dollar",
        symbol: "$",
        code: "DOL",
        style: "american",
    },
    CountryDefinition {
        name: "Albionia",
        currency_name: "Crown",
        symbol: "ℭ",
        code: "CRN",
        style: "british",
    },
    CountryDefinition {
        name: "Ardonia",
        currency_name: "Arden",
        symbol: "₳",
        code: "ARD",
        style: "german",
    },
    CountryDefinition {
        name: "Valoria",
        currency_name: "Valoir",
        symbol: "₶",
        code: "VAL",
        style: "french",
    },
    CountryDefinition {
        name: "Romara",
        currency_name: "Venezio",
        symbol: "Ѵ",
        code: "VEN",
        style: "italian",
    },
    CountryDefinition {
        name: "Soleria",
        currency_name: "Sol",
        symbol: "₷",
        code: "SOLR",
        style: "spanish",
    },
    CountryDefinition {
        name: "Nordmark",
        currency_name: "Krone",
        symbol: "ᛕ",
        code: "KRN",
        style: "nordic",
    },
    CountryDefinition {
        name: "Sarmatia",
        currency_name: "Zorin",
        symbol: "Ꝣ",
        code: "ZOR",
        style: "polish",
    },
    CountryDefinition {
        name: "Danubria",
        currency_name: "Floren",
        symbol: "ƒ",
        code: "FLR",
        style: "hungarian",
    },
    CountryDefinition {
        name: "Carpathia",
        currency_name: "Korin",
        symbol: "₭",
        code: "KOR",
        style: "slavic",
    },
    CountryDefinition {
        name: "Anatria",
        currency_name: "Lira",
        symbol: "₺",
        code: "LIR",
        style: "turkish",
    },
    CountryDefinition {
        name: "Azaria",
        currency_name: "Zinar",
        symbol: "Ƶ",
        code: "ZIN",
        style: "arabian",
    },
    CountryDefinition {
        name: "Indara",
        currency_name: "Rupa",
        symbol: "₹",
        code: "RUP",
        style: "indian",
    },
    CountryDefinition {
        name: "Hanxia",
        currency_name: "Yuan",
        symbol: "元",
        code: "YUA",
        style: "chinese",
    },
    CountryDefinition {
        name: "Pacifica",
        currency_name: "Yenka",
        symbol: "¥",
        code: "YKA",
        style: "japanese",
    },
    CountryDefinition {
        name: "Koryo",
        currency_name: "Won",
        symbol: "₩",
        code: "WON",
        style: "korean",
    },
    CountryDefinition {
        name: "Amazonia",
        currency_name: "Reala",
        symbol: "ℜ",
        code: "REA",
        style: "brazilian",
    },
    CountryDefinition {
        name: "Canadia",
        currency_name: "Maple",
        symbol: "ℳ",
        code: "MAP",
        style: "canadian",
    },
    CountryDefinition {
        name: "Auroria",
        currency_name: "Austral",
        symbol: "Ɑ",
        code: "AUS",
        style: "australian",
    },
    CountryDefinition {
        name: "Savanna",
        currency_name: "Kora",
        symbol: "Ꝁ",
        code: "KRA",
        style: "south_african",
    },
];
