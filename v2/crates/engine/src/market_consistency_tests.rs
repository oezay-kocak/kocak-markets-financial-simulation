use crate::{bond_opening, derivative_daily, investor_financing, investor_market, macro_daily,
    world_config::WorldGenerationConfig, world_start::initialize_genesis};

fn near(actual: f64, expected: f64) {
    assert!((actual - expected).abs() < 1e-8 * expected.abs().max(1.0), "{actual} != {expected}");
}

#[test]
fn w129_credit_counts_all_existing_principal_and_preserves_equity() {
    let mut world = initialize_genesis(WorldGenerationConfig::default()).unwrap();
    let first = world.finance.opening.countries[0].country.clone();
    let second = world.finance.opening.countries[1].country.clone();
    *world.finance.opening.waehrungen_staerke.get_mut(&first).unwrap() = 2.0;
    *world.finance.opening.waehrungen_staerke.get_mut(&second).unwrap() = 0.5;
    let before = investor_market::net_worth(&world);
    assert!(investor_financing::loan(&mut world, &first, before * 1000.0, false).is_err());
    near(investor_market::net_worth(&world), before);
    investor_financing::loan(&mut world, &first, before * 0.20, false).unwrap();
    assert!(investor_financing::loan(&mut world, &second, before * 0.60, false).is_err());
    near(investor_market::net_worth(&world), before);
    investor_financing::loan(&mut world, &first, before * 0.20, true).unwrap();
    near(investor_market::net_worth(&world), before);
}

#[test]
fn w129_bond_price_yield_and_duration_reconcile() {
    let (yield_rate, duration) = bond_opening::market_metrics(100.0, 0.05, 100.0, 10.0, 0.04);
    near(yield_rate, 0.05);
    near(duration, 7.79458114);
    for (years, price) in [(8.2, 104.0), (5.75, 130.0), (0.08, 90.0)] {
        let (yield_rate, _) = bond_opening::market_metrics(100.0, 0.05, price, years, 0.05);
        near(bond_opening::bond_price(100.0, 0.05, yield_rate, years), price);
    }
}

#[test]
fn w129_european_options_respect_parity_and_expiry() {
    for (spot, strike) in [(100.0, 100.0), (78.0, 105.0), (123.0, 92.0)] {
        let call = derivative_daily::european_option(spot, strike, 1.0, 0.05, 0.20, true);
        let put = derivative_daily::european_option(spot, strike, 1.0, 0.05, 0.20, false);
        near(call - put, spot - strike * (-0.05_f64).exp());
        near(derivative_daily::european_option(spot, strike, 0.0, 0.05, 0.20, false),
            (strike - spot).max(0.0));
    }
}

#[test]
fn w129_nonemployment_counts_people_and_curve_can_invert() {
    let mut world = initialize_genesis(WorldGenerationConfig::default()).unwrap();
    world.finance.opening.countries.truncate(2);
    for (c, (rate, gdp)) in world.finance.opening.countries.iter_mut().zip([(0.05, 900.0), (0.25, 100.0)]) {
        c.values.bevoelkerung = 100.0;
        c.values.arbeitslosigkeit = rate;
        c.values.bip_abs = gdp;
    }
    near(macro_daily::global_nonemployment(&world.finance.opening.countries), 0.15);
    let b = world.finance.bonds.bonds[0].clone();
    world.finance.bonds.bonds = [(3.0, 0.10), (5.0, 0.05), (10.0, 0.01)].into_iter().map(|(years, y)| {
        let mut b = b.clone();
        b.issuer_type = "Government".into();
        b.defaulted = None;
        b.maturity_years = years;
        b.yield_to_maturity = y;
        b
    }).collect();
    macro_daily::project_yield_curve(&mut world, false);
    near(world.finance.opening.global_macro["yield_curve_3y10y"], -0.09);
}

#[test]
fn w129_freight_uses_its_index_and_commodity_marks_use_stock_coverage() {
    let mut world = initialize_genesis(WorldGenerationConfig::default()).unwrap();
    let date = crate::daily::today(&world);
    derivative_daily::initial_marks(&mut world, date);
    let mark = |w: &crate::world_start::GenesisWorld, ticker: &str| {
        w.derivatives.iter().find(|r| r.ticker == ticker).unwrap().asset.kurs
    };
    let freight = mark(&world, "FRGT1M");
    let gold = mark(&world, "FXAU1M");
    world.finance.opening.products.iter_mut().find(|r| r.code == "FREIGHT").unwrap()
        .asset.price_index *= 2.0;
    let quantities = world.finance.opening.commodities.iter_mut().find(|r| r.ticker == "XAU").unwrap()
        .asset.quantities.as_mut().unwrap();
    quantities.demand *= 100.0;
    quantities.supply *= 100.0;
    quantities.inventories *= 100.0;
    derivative_daily::initial_marks(&mut world, date);
    near(mark(&world, "FRGT1M"), 2.0 * freight);
    near(mark(&world, "FXAU1M"), gold);
}

#[test]
fn w129_cds_risk_changes_valuation_and_only_default_triggers_payment() {
    use crate::investor_types::{SpotContract, SpotPosition};
    let mut world = initialize_genesis(WorldGenerationConfig::default()).unwrap();
    let asset = &world.finance.market.companies[0];
    let issuer = asset.ticker.clone();
    let currency = asset.asset.land.clone();
    let cds = world.derivatives.iter().find(|r| r.asset.instrument_type == "Corporate Credit Default Swap"
        && r.asset.terms.underlying.as_deref() == Some(issuer.as_str())).unwrap().ticker.clone();
    let date = crate::daily::today(&world);
    let price = |w: &crate::world_start::GenesisWorld| w.derivatives.iter().find(|r| r.ticker == cds).unwrap().asset.kurs;
    world.finance.market.companies[0].asset.rating = "BBB".into();
    derivative_daily::initial_marks(&mut world, date);
    let initial = price(&world);
    world.finance.market.companies[0].asset.rating = "CCC-".into();
    derivative_daily::initial_marks(&mut world, date);
    assert!(price(&world) > initial);
    world.finance.opening.player.depot.insert(cds.clone(), SpotPosition {
        stueck: 2.0, kaufkurs: 8.0, contract: SpotContract {
            instrument_type: Some("Corporate Credit Default Swap".into()),
            underlying: Some(issuer.clone()), underlying_type: Some("Corporate".into()),
            notional: Some(1_000.0), contract_scale: Some(10.0), recovery_rate: Some(0.4),
            ..Default::default()
        }
    });
    let cash = world.finance.opening.player.forex_depot[&currency];
    world.finance.market.companies[0].asset.rating = "D".into();
    crate::investor_accounting::spot_settlements(&mut world);
    assert!(world.finance.opening.player.depot.get(&cds).is_some());
    near(world.finance.opening.player.forex_depot[&currency], cash);
    world.daily.retired_companies.insert(issuer);
    for _ in 0..2 { crate::investor_accounting::spot_settlements(&mut world); }
    assert!(world.finance.opening.player.depot.get(&cds).is_none());
    near(world.finance.opening.player.forex_depot[&currency], cash + 120.0);
}

#[test]
fn w129_dividend_debits_cash_and_cannot_exceed_available_capital() {
    let mut world = initialize_genesis(WorldGenerationConfig::default()).unwrap();
    let company = &mut world.finance.market.companies[0];
    let a = &mut company.asset;
    a.kurs = 100.0;
    a.aktien_anzahl = 10.0;
    a.market_cap = 1000.0;
    a.cash_reserves = 50.0;
    a.dividend_yield = 0.12;
    let mut events = Vec::new();
    near(crate::company_daily::pay_dividend(&company.ticker, a, 5.0, &mut events), 5.0);
    near(a.cash_reserves, 45.0);
    near(a.kurs, 99.5);
    near(a.market_cap, 995.0);
    let [crate::investor_types::PlayerEvent::Dividend { price, rate, .. }] = events.as_slice()
        else { panic!("A single paid dividend is required") };
    near(price * rate, 0.5);
}

#[test]
fn w129_output_uses_production_and_liquidity_uses_bank_deposits() {
    let mut world = initialize_genesis(WorldGenerationConfig::new_world()).unwrap();
    let opening = &world.finance.opening;
    let amounts = opening.countries.iter().map(|c| {
        let banking = c.values.activity.as_ref().unwrap().banking.as_ref().unwrap();
        let cash: f64 = banking.banks.iter().map(|b| b.deposits).sum();
        investor_market::convert(&world, cash, &c.country, "GD")
    }).sum::<f64>() / 1_000_000.0;
    assert!(amounts > 0.0);
    near(opening.global_macro["global_m2"], amounts);
    let reference = crate::macro_daily::liquidity_reference(&world.finance);
    let initial_composite = opening.global_macro["net_liquidity"];
    assert!((0.5..1.5).contains(&(initial_composite / reference)));
    let bank = &mut world.finance.opening.countries[0].values.activity.as_mut().unwrap()
        .banking.as_mut().unwrap().banks[0];
    bank.deposits *= 1.5;
    macro_daily::public_headlines(&mut world);
    assert!(world.finance.opening.global_macro["net_liquidity"] > initial_composite);
    let date = crate::daily::today(&world);
    crate::aggregate_activity::observe(&mut world, date);
    let c = &mut world.finance.opening.countries[0];
    let before = crate::aggregate_activity::state(&c.values).unwrap().today.as_ref().unwrap().real_gdp;
    let activity = c.values.activity.as_mut().unwrap();
    activity.regional_demand.clear();
    activity.exports.clear();
    crate::aggregate_activity::observe(&mut world, date.succ_opt().unwrap());
    let c = &world.finance.opening.countries[0];
    near(crate::aggregate_activity::state(&c.values).unwrap().today.as_ref().unwrap().real_gdp, before);
}

#[test]
fn w131_household_reserves_above_the_income_buffer_feed_no_extra_deposits() {
    use crate::households::{budget, estimated_deposits};
    near(estimated_deposits(120.0, 100.0), 120.0);
    near(estimated_deposits(900.0, 100.0), 300.0);
    near(estimated_deposits(900.0, 80.0), 240.0);
    let mut world = initialize_genesis(WorldGenerationConfig::new_world()).unwrap();
    for c in &mut world.finance.opening.countries {
        let income = budget(&c.values).income;
        c.values.activity.as_mut().unwrap().households.as_mut().unwrap().liquid = income * 25.0;
    }
    let date = crate::daily::today(&world);
    crate::banking::advance(&mut world.finance, date, 1.0).unwrap();
    for c in &world.finance.opening.countries {
        let a = c.values.activity.as_ref().unwrap();
        let bank = a.banking.as_ref().unwrap();
        let measured: f64 = bank.banks.iter().map(|b| b.deposits).sum();
        let company_cash: f64 = world.finance.market.companies.iter()
            .filter(|row| row.asset.land == c.country && row.asset.branche != "Finanzen")
            .map(|row| row.asset.cash_reserves.max(0.0)).sum();
        near(measured, 3.0 * budget(&c.values).income + company_cash);
    }
}
