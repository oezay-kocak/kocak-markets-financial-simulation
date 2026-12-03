use crate::{
    finance_chart, finance_view as view, world_config::WorldGenerationConfig,
    world_start::initialize_genesis,
};
use serde_json::{Value, json};
use std::collections::BTreeSet;
#[test]
fn p43_literal_translation_prefilter_keeps_original_sequential_results() {
    let catalog:Value=serde_json::from_str(include_str!("../data/v1-financial-display.json")).unwrap();
    let mut terms:Vec<_>=catalog["translations"].as_object().unwrap().iter().map(|(a,b)|(a.as_str(),b.as_str().unwrap())).collect();
    terms.sort_by_key(|(a,_)|std::cmp::Reverse(a.chars().count()));
    let reference=|input:&str| {
        let mut out=input.to_owned();
        for &(a,b) in &terms {
            let mut replaced=String::new();let mut at=0;
            while at<out.len(){
                let boundary=out[..at].chars().next_back().is_none_or(|c|!c.is_alphanumeric()&&c!='_');
                if boundary&&out[at..].starts_with(a)&&out[at+a.len()..].chars().next().is_none_or(|c|!c.is_alphanumeric()&&c!='_'){
                    replaced.push_str(b);at+=a.len();
                }else{let c=out[at..].chars().next().unwrap();replaced.push(c);at+=c.len_utf8();}
            }
            out=replaced;
        }
        out
    };
    let mut inputs=vec![String::new(),"Öl Ω\0 quotes \"\\\n🙂".into(),"Funds and ETFs Derivatives Technology Energy".into()];
    for (i,&(a,b)) in terms.iter().enumerate() {
        inputs.extend([a.into(),b.into(),format!("Ω {a} {b} {a}\0")]);
        if i+1<terms.len() {inputs.push(format!("{}{} {}",a,terms[i+1].0,b));}
    }
    // Deterministic arbitrary byte-pair combinations exercise collisions and
    // terms created by a preceding replacement without touching world RNG.
    let alphabet=['A','B','a','e','i','n','s',' ','-','Ö','ß','Ω','🙂','\0'];let mut state=1729u64;
    for n in 0..512 {let mut s=String::new();for _ in 0..n%96 {state=state.wrapping_mul(6364136223846793005).wrapping_add(1);s.push(alphabet[(state>>32) as usize%alphabet.len()]);}inputs.push(s);}
    for input in &inputs {assert_eq!(view::display_text(input),reference(input),"{input:?}");}
    let mut old_ms=vec![];let mut new_ms=vec![];
    for round in 0..4 {
        for optimized in if round%2==0 {[false,true]}else{[true,false]} {
            let start=std::time::Instant::now();let mut count=0;
            for input in &inputs {let s=if optimized {view::display_text(input)} else {reference(input)};count+=std::hint::black_box(s).len();}
            let ms=start.elapsed().as_secs_f64()*1000.;
            if optimized {new_ms.push(ms)}else{old_ms.push(ms)}
            assert!(count>0);
        }
    }
    println!("{}",json!({"translation_cases":inputs.len(),"serial_ms":old_ms,"prefilter_ms":new_ms}));
}
#[test]
fn p36_recent_history_matches_full_instrument_projection_for_every_kind() {
    use crate::daily_types::PricePoint;
    let mut w=initialize_genesis(WorldGenerationConfig::default()).unwrap();
    let history=vec![PricePoint::Legacy((0.010000000000000002,"29.02.1992".into(),"Ω\0 note".into())),PricePoint::Ohlc((4.,"1992-03-01".into(),"".into(),5.,3.,6.)),PricePoint::Legacy((f64::NAN,"undated".into(),"".into()))];
    w.finance.market.companies[0].asset.historie=history.clone();
    w.finance.opening.commodities[0].asset.historie=history.clone();
    w.finance.market.cryptos[0].asset.historie=history.clone();
    w.finance.funds[0].asset.historie=history.clone();
    w.finance.market.indices[0].asset.historie=history.clone();
    w.derivatives[0].asset.historie=history;
    let identities=[("Stock",w.finance.market.companies[0].ticker.as_str()),("Commodity",w.finance.opening.commodities[0].ticker.as_str()),("Crypto",w.finance.market.cryptos[0].ticker.as_str()),("Fund",w.finance.funds[0].ticker.as_str()),("Index",w.finance.market.indices[0].ticker.as_str()),("Derivative",w.derivatives[0].ticker.as_str()),("Bond",w.finance.bonds.bonds[0].symbol.as_str())];
    for (kind,ticker) in identities {
        let full=view::asset_data(&w,kind,ticker).unwrap();
        let old=finance_chart::points(&full["historie"]);
        let new=view::recent_history(&w,kind,ticker).unwrap();
        assert_eq!(serde_json::to_value(old).unwrap(),serde_json::to_value(new).unwrap(),"same original date, NULL, OHLC and float handling: {kind}");
        assert!(view::recent_history(&w,kind,"missing").is_err());
    }
    let fx=&w.finance.opening.forex_history[0];
    assert_eq!(serde_json::to_value(view::recent_history(&w,"Forex",&fx.pair).unwrap()).unwrap(),serde_json::to_value(finance_chart::points(&serde_json::to_value(&fx.points).unwrap())).unwrap());
}

#[test]
fn p34_market_permissions_match_original_lookup_with_collisions_and_reordering() {
    let mut w = initialize_genesis(WorldGenerationConfig::default()).unwrap();
    let assert_original = |w: &crate::world_start::GenesisWorld| {
        for row in view::market_rows(w) {
            let q = crate::investor_market::quote(w, &row.quote.ticker).unwrap();
            assert_eq!(row.quote.spot_allowed, row.quote.asset_type != "Index" && q.spot_allowed);
            assert_eq!(row.quote.future_allowed, row.quote.asset_type != "Index" && q.future_allowed);
        }
    };
    assert_original(&w);
    let ticker = w.finance.market.companies[0].ticker.clone();
    w.finance.funds[0].ticker = ticker.clone();
    w.derivatives[0].ticker = ticker.clone();
    w.derivatives[0].asset.instrument_type = "Option".into();
    w.derivatives[1].ticker = ticker.clone();
    w.derivatives[1].asset.instrument_type = "Future".into();
    assert_original(&w);
    w.derivatives.swap(0, 1);
    w.finance.market.companies.reverse();
    assert_original(&w);
    w.finance.market.indices[0].ticker = ticker;
    assert_original(&w);
}
fn fixture() -> Value {
    serde_json::from_str(include_str!("../tests/fixtures/v1-financial-views.json")).unwrap()
}
fn close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() <= 1e-12_f64.max(expected.abs() * 1e-12),
        "{actual} != {expected}"
    );
}

#[test]
fn p11_original_portfolio_book_precedence_and_exposures() {
    let mut w=initialize_genesis(WorldGenerationConfig::default()).unwrap();let f=fixture();
    let case=&f["portfolio"];
    for pair in case["positions"].as_array().unwrap() {w.finance.opening.player.depot.insert(pair[0].as_str().unwrap().into(),serde_json::from_value(pair[1].clone()).unwrap());}
    for pair in case["futures"].as_array().unwrap() {w.finance.opening.player.perpetuals.insert(pair[0].as_str().unwrap().into(),serde_json::from_value(pair[1].clone()).unwrap());}
    compare(&serde_json::to_value(crate::investor_view::snapshot(&w)).unwrap(),&case["expected"]);
}
fn compare(a: &Value, b: &Value) {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => close(a.as_f64().unwrap(), b.as_f64().unwrap()),
        (Value::Array(a), Value::Array(b)) => {
            assert_eq!(a.len(), b.len());
            for (a, b) in a.iter().zip(b) {
                compare(a, b);
            }
        }
        (Value::Object(a), Value::Object(b)) => {
            for (k, v) in b {
                compare(a.get(k).unwrap_or_else(|| panic!("missing {k}")), v);
            }
        }
        _ => assert_eq!(a, b),
    }
}

#[test]
fn p11_original_candles_ema_drivers_and_owned_bonds() {
    let f = fixture();
    for c in f["charts"].as_array().unwrap() {
        let chart = finance_chart::chart(
            finance_chart::points(&c["history"]),
            c["span"].as_u64().unwrap() as usize,
        )
        .unwrap();
        assert_eq!(chart.interval, c["interval"].as_str().unwrap());
        compare(
            &serde_json::to_value(&chart.candles).unwrap(),
            &c["candles"],
        );
        compare(&serde_json::to_value(&chart.ema).unwrap(), &c["ema"]);
    }
    for c in f["drivers"].as_array().unwrap() {
        assert_eq!(
            view::drivers(&c["asset"], c["kind"].as_str().unwrap()),
            c["summary"].as_str().unwrap()
        );
    }
    for c in f["owned"].as_array().unwrap() {
        compare(&view::owned_bond(&c["input"]), &c["output"]);
    }
    assert!(finance_chart::chart(vec![], 23).is_err());
}

#[test]
fn p11_original_genesis_financial_projections_are_read_only_and_bounded() {
    let w = initialize_genesis(WorldGenerationConfig::default()).unwrap();
    let f = fixture();
    let before = serde_json::to_vec(&w).unwrap();
    let rows = view::market_rows(&w);
    assert_eq!(
        rows.len(),
        w.finance.market.companies.len()
            + w.finance.market.cryptos.len()
            + w.finance.market.indices.len()
            + w.finance.opening.commodities.len()
            + w.finance.funds.len()
            + w.derivatives.len()
    );
    for c in f["market"].as_array().unwrap() {
        let row = rows
            .iter()
            .find(|r| {
                r.quote.ticker == c["ticker"].as_str().unwrap()
                    && r.quote.asset_type == c["kind"].as_str().unwrap()
            })
            .unwrap();
        compare(
            &json!({"region":row.quote.region,"sector":row.quote.sector,"group":row.filter_group,"cap":row.market_cap,"price":row.quote.price,"name":view::display_text(&row.quote.name)}),
            &json!({"region":c["region"],"sector":c["sector"],"group":c["group"],"cap":c["cap"],"price":c["price"],"name":c["name"]}),
        );
    }
    for c in f["details"].as_array().unwrap() {
        let kind = c["kind"].as_str().unwrap();
        let ticker = c["ticker"].as_str().unwrap();
        let d = view::detail(&w, kind, ticker).unwrap();
        let mut actual = serde_json::to_value(&d.supply).unwrap();
        for r in actual.as_array_mut().unwrap() {
            let obj = r.as_object_mut().unwrap();
            let h = obj.remove("history").unwrap();
            obj.insert("company_qty_history".into(), h);
            let p = obj.remove("pressure").unwrap();
            obj.insert("pressure".into(), p);
        }
        compare(&actual, &c["supply"]);
        compare(
            &serde_json::to_value(&d.allocations).unwrap(),
            &c["allocations"],
        );
    }
    let fx = view::forex(&w);
    let expected = f["forex"].as_array().unwrap();
    assert_eq!(fx.len(), expected.len());
    for (a, b) in fx.iter().zip(expected) {
        compare(
            &serde_json::to_value(a).unwrap(),
            &json!({"pair":b["pair"],"base":b["base"],"quote":b["quote"],"source_pair":b["source_pair"],"rate":b["rate"],"change_percent":b["change_percent"]}),
        );
    }
    let page = view::markets(&w, &view::MarketRequest::default());
    assert_eq!(page.rows.len(), 100);
    assert_eq!(page.total, rows.len());
    let last = view::markets(
        &w,
        &view::MarketRequest {
            offset: usize::MAX,
            ..Default::default()
        },
    );
    assert!(last.rows.is_empty());
    let watch = view::markets(
        &w,
        &view::MarketRequest {
            kind: "Watchlist".into(),
            ..Default::default()
        },
    );
    assert!(watch.rows.iter().all(|r| r.watchlist));
    assert!(watch.total > 0 && watch.total <= 7);
    for r in &page.rows {
        let found = view::markets(
            &w,
            &view::MarketRequest {
                kind: r.quote.asset_type.clone(),
                search: r.quote.ticker.clone(),
                region: r.quote.region.clone(),
                group: r.filter_group.clone(),
                ..Default::default()
            },
        );
        assert!(found.rows.iter().any(|a| a.quote.ticker == r.quote.ticker));
    }
    let bonds = view::bonds(&w, &view::BondRequest::default());
    assert!(bonds["total"].as_u64().unwrap() > 0);
    assert!(
        bonds["rows"]
            .as_array()
            .unwrap()
            .iter()
            .all(|b| view::bond_matches_maturity(
                view::number(b, "maturity_years"),
                view::text(&bonds, "maturity")
            ))
    );
    // Preserve V1's overlapping 15Y+ boundary rather than repairing the model.
    assert!(view::bond_matches_maturity(15.1, "7-15Y"));
    assert!(view::bond_matches_maturity(15.1, "15Y+"));
    assert!(view::detail(&w, "Index", &w.finance.market.companies[0].ticker).is_err());
    let _ = view::portfolio_extra(&w);
    assert_eq!(before, serde_json::to_vec(&w).unwrap());
    if let Ok(path) = std::env::var("P11_UI_PROBE") {
        // Small transport fixture from the real engine, not a saved test world.
        let mut w = w;
        let ticker=view::market_rows(&w).into_iter().find(|r|r.quote.asset_type=="Stock"&&r.quote.spot_allowed&&r.quote.future_allowed).unwrap().quote.ticker;
        crate::investor_trading::execute(&mut w,crate::investor_trading::InvestorOrder::Spot {ticker:ticker.clone(),quantity:2.0,side:"BUY".into()}).unwrap();
        crate::investor_trading::execute(&mut w,crate::investor_trading::InvestorOrder::FutureOpen {ticker,direction:"LONG".into(),leverage:2,margin:1000.0}).unwrap();
        for _ in 0..3 {
            crate::daily::step(&mut w).unwrap();
        }
        let mut details = serde_json::Map::new();
        let mut charts = serde_json::Map::new();
        let mut sample = vec![];
        for c in f["details"].as_array().unwrap() {
            let kind = c["kind"].as_str().unwrap();
            let ticker = c["ticker"].as_str().unwrap();
            let key = format!("{kind}:{ticker}");
            details.insert(
                key.clone(),
                serde_json::to_value(view::detail(&w, kind, ticker).unwrap()).unwrap(),
            );
            charts.insert(
                key.clone(),
                serde_json::to_value(
                    finance_chart::chart(view::recent_history(&w, kind, ticker).unwrap(), 132)
                        .unwrap(),
                )
                .unwrap(),
            );
            if let Some(row) = view::market_rows(&w)
                .into_iter()
                .find(|r| r.quote.asset_type == kind && r.quote.ticker == ticker)
            {
                sample.push(row);
            }
        }
        let request = view::BondRequest::default();
        let bonds = view::bonds(&w, &request);
        for b in bonds["rows"].as_array().unwrap() {
            let ticker = view::text(b, "symbol");
            details.insert(
                format!("Bond:{ticker}"),
                serde_json::to_value(view::detail(&w, "Bond", ticker).unwrap()).unwrap(),
            );
            charts.insert(
                format!("Bond:{ticker}"),
                serde_json::to_value(
                    finance_chart::chart(view::recent_history(&w, "Bond", ticker).unwrap(), 132)
                        .unwrap(),
                )
                .unwrap(),
            );
        }
        for fx in view::forex(&w) {
            charts.insert(
                format!("Forex:{}", fx.source_pair),
                serde_json::to_value(
                    finance_chart::chart(
                        view::recent_history(&w, "Forex", &fx.source_pair).unwrap(),
                        132,
                    )
                    .unwrap(),
                )
                .unwrap(),
            );
        }
        let data = json!({"countries":crate::countries::COUNTRIES,"config":w.config,"world":w.summary(),"investor":crate::investor_view::snapshot(&w),"overview":{"forex":view::forex(&w),"strengths":view::currency_strengths(&w),"labels":view::display_labels(),"portfolio":view::portfolio_extra(&w)},"markets":{"rows":sample,"total":sample.len(),"regions":[],"groups":[]},"bonds":bonds,"details":details,"charts":charts});
        std::fs::write(path, serde_json::to_vec(&data).unwrap()).unwrap();
    }
}

fn original_markets(w: &crate::world_start::GenesisWorld, r: &view::MarketRequest) -> view::MarketPage {
    let mut rows = view::market_rows(w);
    let accepted = |a: &&view::MarketRow| {
        r.kind.is_empty()
            || r.kind == "All"
            || r.kind == "Watchlist"
            || a.quote.asset_type == r.kind
    };
    let values: BTreeSet<String> = rows
        .iter()
        .filter(accepted)
        .map(|r| r.quote.region.clone())
        .collect();
    let mut regions: Vec<String> = w
        .finance
        .opening
        .countries
        .iter()
        .map(|c| c.country.clone())
        .filter(|c| values.contains(c))
        .collect();
    regions.extend(
        values
            .into_iter()
            .filter(|s| !w.finance.opening.countries.iter().any(|c| c.country == *s)),
    );
    let groups = rows
        .iter()
        .filter(|a| {
            r.kind.is_empty()
                || r.kind == "All"
                || r.kind == "Watchlist"
                || a.quote.asset_type == r.kind
        })
        .map(|r| r.filter_group.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let query = r.search.trim().to_lowercase();
    let exact = rows.iter().any(|a| a.quote.ticker.to_lowercase() == query);
    rows.retain(|a| {
        let q = &a.quote;
        (r.kind.is_empty()
            || r.kind == "All"
            || r.kind == q.asset_type
            || r.kind == "Watchlist" && a.watchlist)
            && (r.region.is_empty() || r.region == q.region)
            && (r.group.is_empty() || r.group == a.filter_group)
            && (query.is_empty()
                || if exact {
                    q.ticker.to_lowercase() == query
                } else {
                    format!(
                        "{} {} {} {} {} {} {} {} {}",
                        q.ticker,
                        q.name,
                        if q.asset_type == "Fund" {
                            "Funds and ETFs"
                        } else if q.asset_type == "Derivative" {
                            "Derivatives"
                        } else {
                            &q.asset_type
                        },
                        q.region,
                        q.sector,
                        a.filter_group,
                        view::display_text(&q.name),
                        view::label(&q.region),
                        format!("{} {}", view::label(&q.sector), view::label(&a.filter_group))
                    )
                    .to_lowercase()
                    .contains(&query)
                })
    });
    rows.sort_by(|a, b| {
        let order = match r.sort.as_str() {
            "price" => a.quote.price.total_cmp(&b.quote.price),
            "change" => a.quote.change.total_cmp(&b.quote.change),
            "market_cap" => a.market_cap.total_cmp(&b.market_cap),
            "name" => view::display_text(&a.quote.name)
                .to_lowercase()
                .cmp(&view::display_text(&b.quote.name).to_lowercase()),
            "region" => view::label(&a.quote.region)
                .to_lowercase()
                .cmp(&view::label(&b.quote.region).to_lowercase()),
            "sector" => view::label(&a.quote.sector)
                .to_lowercase()
                .cmp(&view::label(&b.quote.sector).to_lowercase()),
            "asset_type" => a.quote.asset_type.cmp(&b.quote.asset_type),
            "watchlist" => a.watchlist.cmp(&b.watchlist),
            _ => a.quote.ticker.cmp(&b.quote.ticker),
        };
        if r.descending { order.reverse() } else { order }
    });
    let total = rows.len();
    let mut rows: Vec<_> = rows.into_iter().skip(r.offset).take(100).collect();
    for r in &mut rows {
        r.quote.name = view::display_text(&r.quote.name);
    }
    view::MarketPage {
        rows,
        total,
        regions,
        groups,
    }
}

#[test]
fn p38_borrowed_market_pages_match_original_filters_sorts_collisions_and_offsets() {
    let mut w=initialize_genesis(WorldGenerationConfig::default()).unwrap();
    w.finance.market.companies[0].asset.name="Ω Oil und Gas".into();
    let ticker=w.finance.market.companies[0].ticker.clone();
    w.finance.funds[0].ticker=ticker.clone(); w.derivatives[0].ticker=ticker.clone();
    w.finance.market.indices[0].ticker=ticker;
    for kind in ["All","Stock","Fund","Index","Derivative","Watchlist","missing"] {
        for sort in ["ticker","name","price","change","market_cap","region","sector","asset_type","watchlist"] {
            for (search,descending,offset) in [("",false,0),("oil",true,5),("Ω",false,1),("",true,5000)] {
                let r=view::MarketRequest{kind:kind.into(),sort:sort.into(),search:search.into(),descending,offset,..Default::default()};
                assert_eq!(serde_json::to_vec(&view::markets(&w,&r)).unwrap(),serde_json::to_vec(&original_markets(&w,&r)).unwrap(),"{r:?}");
            }
        }
    }
}
