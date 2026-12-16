use super::*;
use model::parse_price;

#[test]
fn purchase_totals_exclude_full_price_until_sale_is_cancelled() {
    let mut board = Item::new(Category::Keyboard);
    board.price = parse_price("150000").unwrap();
    let mut rest = Item::new(Category::Switch);
    rest.price = parse_price("350000").unwrap();
    let sum = |b: &Item| money(purchase_totals(&[b, &rest])["KRW"]);
    assert_eq!(sum(&board), "500,000");
    board.disposal_price = parse_price("100000").unwrap();
    assert_eq!(sum(&board), "350,000");
    board.disposal_currency = "USD".into();
    board.disposal_price = Some(0);
    assert_eq!(sum(&board), "350,000");
    assert_eq!(purchase_totals(&[&board])["KRW"], 0);
    board.disposal_price = None;
    assert_eq!(sum(&board), "500,000");
}

#[test]
fn disposal_debits_only_installed_parts_once_and_restores_them() {
    let mut db = Store::init(rusqlite::Connection::open_in_memory().unwrap()).unwrap();
    let mut make = |category, name: &str, quantity| {
        let mut part = Item::new(category);
        part.quantity = quantity;
        part.name = name.into();
        db.save(&part, None).unwrap()
    };
    let sw = make(Category::Switch, "리니어", 90);
    let caps = make(Category::Keycaps, "PBT", 1);
    let pad = make(Category::Accessory, "폼", 2);
    let mut board = Item::new(Category::Keyboard);
    board.name = "65".into();
    board.mounted.insert(sw, 67);
    board.mounted.insert(pad, 1);
    board.cap_links.insert(caps);
    board.price = Some(500000);
    let id = db.save(&board, None).unwrap();
    let mut other = Item::new(Category::Keyboard);
    other.name = "매크로".into();
    other.mounted.insert(sw, 10);
    let other_id = db.save(&other, None).unwrap();
    let get = |db: &Store, id| {
        db.load()
            .unwrap()
            .into_iter()
            .find(|i| i.id == Some(id))
            .unwrap()
    };
    let mut attached = get(&db, sw);
    attached.disposal_price = Some(0);
    assert!(db.save(&attached, None).is_err());
    board.id = Some(id);
    board.disposal_price = Some(0);
    board.disposal_currency = "USD".into();
    db.save(&board, None).unwrap();
    let mut sold = get(&db, id);
    assert!(sold.disposed() && sold.mounted.is_empty() && sold.cap_links.is_empty());
    assert_eq!(sold.price, Some(500000));
    assert_eq!(get(&db, sw).quantity, 23);
    assert_eq!(get(&db, sw).remaining(), 13);
    assert_eq!(get(&db, other_id).mounted[&sw], 10);
    assert_eq!(get(&db, caps).quantity, 0);
    assert_eq!(get(&db, pad).quantity, 1);
    assert!(db.delete(caps).is_err());
    sold.disposal_price = Some(150000);
    db.save(&sold, None).unwrap();
    assert_eq!(get(&db, sw).quantity, 23);
    let mut block = get(&db, caps);
    block.disposal_price = Some(1);
    db.save(&block, None).unwrap();
    sold.disposal_price = None;
    assert!(db.save(&sold, None).is_err());
    assert_eq!(get(&db, sw).quantity, 23);
    assert!(get(&db, id).disposed());
    block.disposal_price = None;
    db.save(&block, None).unwrap();
    db.save(&sold, None).unwrap();
    assert_eq!(get(&db, sw).quantity, 90);
    assert_eq!(get(&db, id).mounted, board.mounted);
    assert_eq!(get(&db, id).cap_links, board.cap_links);
    assert_eq!(get(&db, caps).quantity, 1);
    assert_eq!(get(&db, pad).quantity, 2);
    assert_eq!(db.history(id).unwrap().len(), 3);
}

#[test]
fn search_layout_and_switch_type_by_alias() {
    let mut board = Item::new(Category::Keyboard);
    board.spec = "87".into();
    board.maker = "VGN".into();
    for q in ["87키", "87 key", "VGN TKL", "텐키리스", "배열 87"] {
        assert!(board.matches(q), "{q}");
    }
    assert!(!board.matches("풀배열"));
    board.spec.clear();
    board.extra.push(("배열".into(), "Alice".into()));
    assert!(board.matches("앨리스"));
    let mut sw = Item::new(Category::Switch);
    sw.spec = "Silent Linear / 윤활".into();
    assert_eq!(sw.filter_spec(), "Silent Linear");
    assert!(sw.matches("저소음 리니어"));
    assert!(!sw.matches("택타일"));
    sw.spec.clear();
    sw.subgroup = "택타일".into();
    assert!(sw.matches("Tactile"));
    sw.extra.push(("스위치 타입".into(), "Clicky".into()));
    assert!(sw.matches("클리키"));
}

#[test]
fn every_category_keeps_its_cover_and_gallery() {
    let mut db = Store::init(rusqlite::Connection::open_in_memory().unwrap()).unwrap();
    let ctx = Context::default();
    let cover = photo::encode(image::DynamicImage::new_rgb8(2, 1)).unwrap();
    let extra = photo::encode(image::DynamicImage::new_rgb8(1, 2)).unwrap();
    for category in Category::ALL {
        let mut item = Item::new(category);
        item.name = category.label().into();
        item.gallery.push(extra.clone());
        let id = db.save(&item, Some(&cover)).unwrap();
        let mut items = db.load().unwrap();
        let mut editor = Editor::new(&ctx, items.remove(0), &db, &items).unwrap();
        assert_eq!(db.photo(id).unwrap().as_ref(), Some(&cover));
        assert_eq!(editor.item.gallery, item.gallery);
        editor.item.gallery[0] = cover.clone();
        db.save(&editor.item, Some(&extra)).unwrap();
        assert_eq!(db.photo(id).unwrap().as_ref(), Some(&extra));
        assert_eq!(gallery::load(&db, id).unwrap(), editor.item.gallery);
        db.delete(id).unwrap();
        assert!(gallery::load(&db, id).unwrap().is_empty());
    }
}

#[test]
fn purchase_dates_are_optional_searchable_and_validated() {
    let mut item: Item = serde_json::from_str(
        r#"{"category":"Switch","name":"Sample","quantity":1,"currency":"KRW"}"#,
    )
    .unwrap();
    assert!(item.purchase_date.is_empty());
    let mut db = Store::init(rusqlite::Connection::open_in_memory().unwrap()).unwrap();
    for date in ["2023-02-29", "2024-04-31", "2024-1-1", "0000-01-01"] {
        item.purchase_date = date.into();
        assert!(db.save(&item, None).is_err());
    }
    item.purchase_date = "2024-02-29".into();
    db.save(&item, None).unwrap();
    let mut saved = db.load().unwrap().remove(0);
    assert!(saved.matches("2024-02"));
    saved.purchase_date.clear();
    db.save(&saved, None).unwrap();
    assert!(db.load().unwrap()[0].purchase_date.is_empty());
}

#[test]
fn money_is_exact_and_round_trips() {
    for (input, formatted) in [
        ("12345.60", "12,345.6"),
        ("0.0001", "0.0001"),
        ("10,000", "10,000"),
        ("0", "0"),
    ] {
        let value = parse_price(input).unwrap().unwrap();
        assert_eq!(money(value.into()), formatted);
        assert_eq!(parse_price(formatted), Ok(Some(value)));
    }
    assert_eq!(parse_price(""), Ok(None));
    for invalid in ["1,00", "-12", "2.12555", "1.2.3", "1e4"] {
        assert!(parse_price(invalid).is_err());
    }
}

#[test]
fn switch_pressures_reuse_existing_user_fields_without_losing_conflicts() {
    let mut store = Store::init(rusqlite::Connection::open_in_memory().unwrap()).unwrap();
    let mut sw = Item::new(Category::Switch);
    sw.name = "Linear".into();
    sw.extra = vec![
        ("입력압".into(), "35±2".into()),
        ("작동압 (gf)".into(), "35±2".into()),
        ("바닥압".into(), "45".into()),
        ("스프링".into(), "20mm".into()),
    ];
    store.save(&sw, None).unwrap();
    let mut read = store.load().unwrap().remove(0);
    assert_eq!(read.variant, "35±2");
    assert_eq!(read.bottom_out, "45");
    assert_eq!(read.extra, sw.extra[3..]);
    read.extra.push(("바닥압 (gf)".into(), "50".into()));
    read.normalize_switch_pressures();
    assert_eq!(read.bottom_out, "45");
    assert_eq!(read.extra[1].1, "50");
    sw.category = Category::Keyboard;
    sw.normalize_switch_pressures();
    assert_eq!(sw.extra.len(), 4);
}

#[test]
fn import_preserves_owned_data_and_custom_categories() {
    let mut store = Store::init(rusqlite::Connection::open_in_memory().unwrap()).unwrap();
    let mut item = Item::new(Category::Switch);
    item.subgroup = "저소음 리니어".into();
    item.quantity = 90;
    item.price = parse_price("11.99").unwrap();
    item.currency = "USD".into();
    let mut data = Item::new(Category::Switch);
    data.name = "Demo".into();
    data.subgroup = "Linear".into();
    data.variant = "35".into();
    data.extra.push(("스템 재질".into(), "POM".into()));
    item.fill_specs(data.clone());
    item.fill_specs(data);
    assert_eq!(item.extra.len(), 1);
    assert_eq!(item.variant, "35");
    assert_eq!(item.quantity, 90);
    assert_eq!(item.currency, "USD");
    assert_eq!(item.price, Some(119900));
    let id = store.save(&item, None).unwrap();
    assert!(store.load().unwrap()[0].matches("저소음 pom"));
    store.delete(id).unwrap();
    assert_eq!(
        store.groups().unwrap(),
        vec![(Category::Switch, "저소음 리니어".into())]
    );
}

#[test]
fn home_navigation() {
    let ctx = Context::default();
    home::theme(&ctx);
    let art = Art::load(&ctx).unwrap();
    let click = |x: f32, y: f32| {
        let pos = pos2(x, y);
        let mut action = None;
        for pressed in [None, Some(true), Some(false)] {
            let mut input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280., 800.))),
                ..Default::default()
            };
            input.events.push(Event::PointerMoved(pos));
            if let Some(pressed) = pressed {
                input.events.push(Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::default(),
                });
            }
            ctx.run_ui(input, |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                action = home::header(ui, Page::Home).or(action);
                ScrollArea::vertical().show(ui, |ui| {
                    action = home::landing(ui, &art, &[]).or(action);
                });
            })
            .drop_without_applying_deltas();
        }
        action
    };
    assert!(matches!(click(167., 455.), Some(Action::Add)));
    assert!(matches!(
        click(318., 455.),
        Some(Action::Go(Page::List(None)))
    ));
    assert!(matches!(
        click(433., 680.),
        Some(Action::Go(Page::List(Some(Category::Switch))))
    ));
    assert!(matches!(click(1100., 35.), Some(Action::Search)));
    assert!(matches!(click(1176., 35.), Some(Action::Settings)));
}

#[test]
fn currency_and_display_preferences_persist() {
    let mut db = Store::init(rusqlite::Connection::open_in_memory().unwrap()).unwrap();
    db.0.execute(
        "INSERT INTO preferences VALUES ('ui', ?)",
        [r#"{"currency":"USD"}"#],
    )
    .unwrap();
    let mut pref = settings::Preferences::load(&db);
    assert_eq!(pref.currency, "USD");
    assert!(!pref.hide_purchase_totals);
    pref.hide_purchase_totals = true;
    assert_eq!(pref.language, i18n::Language::Korean);
    pref.language = i18n::Language::Traditional;
    pref.view = views::View::Thumbnails;
    pref.currency = "CNY".into();
    pref.snapshot[3] = false;
    pref.save(&db).unwrap();
    let loaded = settings::Preferences::load(&db);
    assert_eq!(loaded.language, i18n::Language::Traditional);
    assert_eq!(loaded.view, views::View::Thumbnails);
    assert_eq!(loaded.currency, "CNY");
    assert!(loaded.hide_purchase_totals);
    assert!(!loaded.snapshot[3]);
    let mut switches = Item::new(Category::Switch);
    switches.name = "테스트".into();
    switches.currency = loaded.currency;
    switches.price = parse_price("16.80").unwrap();
    db.save(&switches, None).unwrap();
    let item = db.load().unwrap().remove(0);
    assert_eq!(item.currency, "CNY");
    assert_eq!(item.price, Some(168000));
}

#[test]
fn keycaps_are_linked_both_ways() {
    let mut db = Store::init(rusqlite::Connection::open_in_memory().unwrap()).unwrap();
    let mut caps = Item::new(Category::Keycaps);
    caps.name = "테스트 키캡".into();
    let cid = db.save(&caps, None).unwrap();
    let mut board = Item::new(Category::Keyboard);
    board.name = "키보드".into();
    board.cap_links.insert(cid);
    let bid = db.save(&board, None).unwrap();
    assert!(
        db.load()
            .unwrap()
            .iter()
            .find(|i| i.id == Some(cid))
            .unwrap()
            .cap_links
            .contains(&bid)
    );
    assert!(db.delete(cid).is_err());
    assert!(db.save(&board, None).is_err());
    board.id = Some(bid);
    board.cap_links.clear();
    db.save(&board, None).unwrap();
    db.delete(cid).unwrap();
    assert_eq!(db.history(bid).unwrap().len(), 2);
}
