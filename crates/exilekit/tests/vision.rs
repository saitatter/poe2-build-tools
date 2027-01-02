// SPDX-License-Identifier: AGPL-3.0-only
//! Offline tests of image reading and drawing: stash tab grid/hand/paint, Expedition icons/detonator/counter/walls/follow.
use exilekit::{
    expedition::{
        self, Marks, Target, counter,
        follow::Follow,
        vision::{self, learn},
        walls::{self, Sight},
    },
    items::read_items,
    stash_grid::{self, CLOSE_BUTTON, GRID, Grid, TINTS},
    stash_hand::Collector,
    stash_paint,
    stash_tab::StashItem,
};
use image::{Rgb, RgbImage, Rgba, RgbaImage, imageops};
use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
};

fn draw_rect(img: &mut RgbImage, x0: i32, y0: i32, x1: i32, y1: i32, color: Rgb<u8>) {
    let (w, h) = (img.width() as i32, img.height() as i32);
    for y in y0.max(0)..=y1.min(h - 1) {
        for x in x0.max(0)..=x1.min(w - 1) {
            img.put_pixel(x as u32, y as u32, color);
        }
    }
}

fn draw_line(img: &mut RgbImage, (x0, y0): (f64, f64), (x1, y1): (f64, f64), width: i32, color: Rgb<u8>) {
    let steps = (x1 - x0).hypot(y1 - y0).ceil().max(1.0) as i32 * 2;
    let half = width / 2;
    let (w, h) = (img.width() as i32, img.height() as i32);
    for i in 0..=steps {
        let t = i as f64 / steps as f64;
        let cx = (x0 + (x1 - x0) * t).round() as i32;
        let cy = (y0 + (y1 - y0) * t).round() as i32;
        for dy in -half..=half {
            for dx in -half..=half {
                let (px, py) = (cx + dx, cy + dy);
                if px >= 0 && px < w && py >= 0 && py < h {
                    img.put_pixel(px as u32, py as u32, color);
                }
            }
        }
    }
}

fn draw_ellipse(img: &mut RgbImage, x0: f64, y0: f64, x1: f64, y1: f64, color: Rgb<u8>) {
    let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let (rx, ry) = (((x1 - x0) / 2.0).max(1.0), ((y1 - y0) / 2.0).max(1.0));
    let (w, h) = (img.width() as i32, img.height() as i32);
    for y in (y0.floor() as i32).max(0)..=(y1.ceil() as i32).min(h - 1) {
        for x in (x0.floor() as i32).max(0)..=(x1.ceil() as i32).min(w - 1) {
            let dx = (x as f64 - cx) / rx;
            let dy = (y as f64 - cy) / ry;
            if dx * dx + dy * dy <= 1.0 {
                img.put_pixel(x as u32, y as u32, color);
            }
        }
    }
}

const STASH_ITEMS: [(usize, usize, usize, usize, usize, bool); 10] = [
    (0, 0, 2, 2, 0, true),
    (0, 2, 4, 2, 0, true),
    (0, 4, 3, 2, 1, false),
    (0, 6, 4, 2, 1, true),
    (2, 0, 1, 1, 1, true),
    (2, 1, 1, 1, 1, true),
    (3, 0, 2, 2, 0, true),
    (3, 4, 1, 2, 1, true),
    (10, 4, 1, 1, 1, true),
    (11, 4, 1, 1, 1, true),
];

fn make_tab(items: &[(usize, usize, usize, usize, usize, bool)]) -> RgbImage {
    let grid = stash_grid::parse_grid(GRID).unwrap();
    let mut img = RgbImage::from_pixel(900, 1050, Rgb([3, 3, 3]));
    let corner = |r: usize, c: usize| ((grid.x + grid.cell * c as f64).round() as i32, (grid.y + grid.cell * r as f64).round() as i32);
    for &(r, c, h, w, tint, _) in items {
        let (x0, y0) = corner(r, c);
        let (x1, y1) = corner(r + h, c + w);
        draw_rect(&mut img, x0, y0, x1, y1, Rgb(TINTS[tint]));
    }
    for n in 0..=12 {
        let (lx0, ly0) = corner(n, 0);
        let (lx1, ly1) = corner(n, 12);
        draw_line(&mut img, (lx0 as f64, ly0 as f64), (lx1 as f64, ly1 as f64), 2, Rgb([66, 39, 21]));
        let (vx0, vy0) = corner(0, n);
        let (vx1, vy1) = corner(12, n);
        draw_line(&mut img, (vx0 as f64, vy0 as f64), (vx1 as f64, vy1 as f64), 2, Rgb([66, 39, 21]));
    }
    for &(r, c, h, w, _, full) in items {
        let (left, top) = corner(r, c);
        let (right, bottom) = corner(r + h, c + w);
        if full {
            draw_ellipse(&mut img, (left + 8) as f64, (top + 8) as f64, (right - 8) as f64, (bottom - 8) as f64, Rgb([150, 120, 80]));
        } else {
            draw_line(&mut img, ((right - 12) as f64, (top + 10) as f64), ((right - 30) as f64, (top + 60) as f64), 7, Rgb([150, 120, 80]));
            draw_line(&mut img, ((left + 12) as f64, (bottom - 10) as f64), ((left + 30) as f64, (bottom - 60) as f64), 7, Rgb([150, 120, 80]));
        }
    }
    img
}

fn full_screen(picture: &RgbImage) -> RgbImage {
    let mut screen = RgbImage::from_pixel(2560, 1440, Rgb([3, 3, 3]));
    imageops::overlay(&mut screen, picture, 0, 0);
    screen
}

#[test]
fn stash_grid_boxes_quad_hand_and_paint() {
    let grid = stash_grid::parse_grid(GRID).unwrap();
    let img = make_tab(&STASH_ITEMS);
    let occupied = stash_grid::occupied_cells(&img, grid);
    let found = stash_grid::boxes(&img, grid, &occupied);
    let mut expected: Vec<(usize, usize, usize, usize, bool)> = STASH_ITEMS.iter().map(|&(r, c, h, w, _, _)| (r, c, h, w, true)).collect();
    expected.sort();
    assert_eq!(found, expected);

    let empty = make_tab(&[]);
    assert!(stash_grid::boxes(&empty, grid, &stash_grid::occupied_cells(&empty, grid)).is_empty());

    // normal & quad tab at 1080p and 1440p
    let scr = full_screen(&img);
    for times in [0.75_f64, 1.0] {
        for quad in [false, true] {
            let mut pic = imageops::resize(&scr, (2560.0 * times).round() as u32, (1440.0 * times).round() as u32, imageops::FilterType::Lanczos3);
            if quad {
                let side = (grid.cell * 12.0).round() as u32;
                let crop = imageops::crop_imm(&scr, grid.x.round() as u32, grid.y.round() as u32, side, side).to_image();
                let small_side = (side as f64 * times / 2.0).round() as u32;
                let small = imageops::resize(&crop, small_side, small_side, imageops::FilterType::Lanczos3);
                for n in 0..4 {
                    let dx = ((grid.x + (n % 2) as f64 * grid.cell * 6.0) * times).round() as i64;
                    let dy = ((grid.y + (n / 2) as f64 * grid.cell * 6.0) * times).round() as i64;
                    imageops::overlay(&mut pic, &small, dx, dy);
                }
            }
            let g = stash_grid::tab_grid(&pic, None);
            assert_eq!(g.columns, if quad { 24 } else { 12 }, "times={times} quad={quad}");
            let b = stash_grid::boxes(&pic, g, &stash_grid::occupied_cells(&pic, g));
            assert_eq!(b.len(), STASH_ITEMS.len() * if quad { 4 } else { 1 }, "times={times} quad={quad}");
        }
    }

    // hand collector
    let mut screen = full_screen(&img);
    draw_rect(&mut screen, CLOSE_BUTTON.0 as i32, CLOSE_BUTTON.1 as i32, CLOSE_BUTTON.2 as i32, CLOSE_BUTTON.3 as i32, Rgb([150, 20, 20]));
    let ring = |name: &str| format!("Item Class: Rings\nRarity: Rare\n{name}\nGold Ring");
    let staff = "Item Class: Staves\nRarity: Rare\nShell\nStaff";
    let spot = |r: usize, c: usize| (grid.x + grid.cell * (c as f64 + 0.5), grid.y + grid.cell * (r as f64 + 0.5));
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("open.txt");
    let mut hand = Collector::new(&path, (screen.width(), screen.height())).unwrap();
    let cropped = imageops::crop_imm(&screen, 0, 0, 900, 900).to_image();
    assert!(hand.take_image(&cropped).unwrap().contains("whole screen"));
    assert!(hand.take_image(&RgbImage::new(screen.width(), screen.height())).unwrap().contains("not look open"));
    hand.take_image(&screen);
    hand.take_text(staff, spot(1, 3));
    hand.take_text(&ring("A"), spot(2, 0));
    hand.take_text(&ring("B"), spot(2, 1));
    hand.take_text(&ring("B"), spot(2, 1));
    hand.take_text("some chat text", spot(2, 1));
    let mut cells: Vec<(usize, usize, usize, usize)> = hand.items.iter().map(|i| (i.0, i.1, i.2, i.3)).collect();
    cells.sort();
    assert_eq!(cells, vec![(0, 2, 4, 2), (2, 0, 1, 1), (2, 1, 1, 1)]);
    assert!(hand.finish());
    assert_eq!(read_items(&path).unwrap().len(), 3);
    assert!(stash_grid::picture_beside(&path).exists());

    // paint + save_picture roundtrip
    let pic_path = stash_grid::picture_beside(&path);
    stash_grid::save_picture(&img, grid, &pic_path).unwrap();
    let (loaded_pic, loaded_grid) = stash_paint::tab_picture(&path, &[], None).unwrap();
    assert!(loaded_pic.width() < img.width());
    assert_eq!(
        loaded_pic.get_pixel((loaded_grid.x + grid.cell).round() as u32, (loaded_grid.y + 5.0).round() as u32),
        img.get_pixel((grid.x + grid.cell).round() as u32, (grid.y + 5.0).round() as u32)
    );
    let rates = BTreeMap::from([("divine".into(), 300.0), ("chaos".into(), 15.0)]);
    let item = StashItem {
        title: "Dire Loop, Ruby Ring".into(),
        verdict: Some("CRAFT".into()),
        worth: Some(30.0),
        listed: Some(90.0),
        state: "done".into(),
        cell: (2, 0, 1, 1),
        ..StashItem::default()
    };
    let (_view, scale, at) = stash_paint::paint(&loaded_pic, loaded_grid, std::slice::from_ref(&item), &rates, (500, 500), |_| true, None, &[], &HashMap::new());
    let b = stash_paint::box_of(item.cell, loaded_grid, scale, at);
    assert!(stash_paint::item_at(std::slice::from_ref(&item), loaded_grid, scale, at, (b.0 + b.2) / 2, (b.1 + b.3) / 2).is_some());
    assert!(stash_paint::item_at(std::slice::from_ref(&item), loaded_grid, scale, at, 499, 499).is_none());
    assert_eq!(stash_paint::with_icon("listed 2 chaos", &HashMap::from([("chaos".into(), RgbaImage::new(1, 1))])), Some(("listed 2".into(), "chaos".into(), "".into())));
    assert_eq!(stash_paint::with_icon("2 chaos?", &HashMap::from([("chaos".into(), RgbaImage::new(1, 1))])), Some(("2".into(), "chaos".into(), "?".into())));
    assert!(stash_paint::with_icon("Adds 1 to 5 chaos damage", &HashMap::from([("chaos".into(), RgbaImage::new(1, 1))])).is_none());
    let _ = Grid { x: 0.0, y: 0.0, cell: 1.0, columns: 12, rows: 12 };
}

#[test]
fn expedition_counter_real_image() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/expedition_counter.png");
    let counters = image::open(&path).unwrap().to_rgb8();
    let got: Vec<Option<(u32, bool)>> = (0..180).step_by(36).map(|y| counter::read(&imageops::crop_imm(&counters, 0, y, 98, 36).to_image())).collect();
    assert_eq!(got, vec![Some((15, false)), Some((5, false)), Some((18, false)), Some((2, true)), Some((14, true))]);
    assert!(counter::on_screen(&RgbImage::new(2560, 1440)).is_none());
}

fn lcg_next(state: &mut u64) -> f64 {
    *state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    ((*state >> 33) as f64) / (u32::MAX as f64 / 2.0)
}

#[test]
fn expedition_walls_and_sight() {
    let mut seed = 7u64;
    let mut scene = RgbImage::new(1600, 1440);
    for y in 0..1440u32 {
        for x in 0..1600u32 {
            let n = (lcg_next(&mut seed) - 0.5) * 40.0;
            let clamp = |v: f64| v.clamp(0.0, 255.0) as u8;
            scene.put_pixel(x, y, Rgb([clamp(70.0 + n), clamp(58.0 + n), clamp(45.0 + n)]));
        }
    }
    let poly = |img: &mut RgbImage, pts: &[(f64, f64)]| {
        for w in pts.windows(2) {
            draw_line(img, w[0], w[1], 3, Rgb([110, 105, 150]));
        }
    };
    poly(&mut scene, &[(300.0, 300.0), (900.0, 260.0), (1200.0, 420.0)]);
    poly(&mut scene, &[(1200.0, 450.0), (1180.0, 900.0), (700.0, 960.0)]);
    poly(&mut scene, &[(670.0, 960.0), (320.0, 900.0), (300.0, 300.0)]);
    poly(&mut scene, &[(600.0, 500.0), (820.0, 480.0), (850.0, 640.0), (640.0, 680.0), (600.0, 500.0)]);

    let icons = vec![
        Target::new("currency", 420.0, 420.0),
        Target::new("remnant", 1050.0, 500.0),
        Target::new("unique", 500.0, 800.0),
        Target::new("remnant", 1000.0, 820.0),
        Target::new("detonator", 700.0, 380.0),
    ];
    let outline = walls::outlines(&scene);
    let ground = walls::ground(&outline, &icons).unwrap();
    assert!(ground.on(&[(400.0, 700.0), (950.0, 700.0), (700.0, 800.0), (1100.0, 600.0)]).into_iter().all(|v| v));
    assert!(!ground.on(&[(720.0, 580.0), (240.0, 600.0), (1260.0, 600.0), (700.0, 1020.0), (600.0, 220.0)]).into_iter().any(|v| v));
    assert!(!ground.on(&[(-5.0, 10.0), (99999.0, 10.0)]).into_iter().any(|v| v));
    assert!(walls::ground(&outline, &[Target::new("cave", 400.0, 400.0)]).is_none());

    // wire across island is crossed, wire inside open ground is not
    assert_eq!(ground.crossed(&[(560.0, 580.0), (400.0, 700.0)], &[(900.0, 580.0), (560.0, 760.0)]), vec![true, false]);

    // multi-frame Sight fades transient false line
    let flash = |n: i32| {
        let mut out = RgbImage::new(scene.width(), scene.height());
        imageops::overlay(&mut out, &scene, (12 * n) as i64, (-8 * n) as i64);
        draw_line(&mut out, ((400 + 150 * n) as f64, 650.0), ((500 + 150 * n) as f64, 800.0), 3, Rgb([110, 105, 150]));
        out
    };
    let mut sight = Sight::new(walls::evidence(&flash(0), (0, 0)));
    let before = sight.outlines();
    let has_false = |o: &walls::Outline| (330..395).any(|y| (205..245).any(|x| o.lines[y * o.half_width + x]));
    assert!(has_false(&before));
    for n in 1..=3 {
        sight.add(&walls::evidence(&flash(n), (12 * n, -8 * n)));
    }
    let after = sight.outlines();
    assert!(!has_false(&after));
    let g2 = walls::ground(&after, &icons).unwrap();
    assert_eq!(g2.on(&[(400.0, 700.0), (950.0, 700.0), (720.0, 580.0), (240.0, 600.0)]), vec![true, true, false, false]);

    // planner respects ground
    let values = expedition::parse_values("").unwrap();
    let mut marks = Marks::new(icons[..4].to_vec(), Some((700.0, 380.0)));
    marks.ground = Some(ground);
    let (chain, _) = marks.plan(15, 110.0, 38.0, &values, None, &[]);
    assert!(chain.len() > 3);
    assert!(marks.ground.as_ref().unwrap().on(&chain.iter().map(|s| s.at).collect::<Vec<_>>()).into_iter().all(|v| v));
}

#[test]
fn sockets_stay_inside_their_item() {
    let item = |text: &str| StashItem { text: text.into(), ..StashItem::default() };
    let (two, runes) = stash_paint::sockets(&item("Item Class: Boots\n--------\nSockets: S S\n--------\n+12% to Fire Resistance (rune)"), (140.0, 140.0), 70.0);
    assert!(two.len() == 2 && runes);
    // six in the smallest box still fit
    let (six, runes) = stash_paint::sockets(&item("Sockets: S S S S S S"), (35.0, 70.0), 35.0);
    assert!(six.len() == 6 && !runes);
    assert!(six.iter().all(|&(x, y, side)| x >= 0.0 && x + side <= 35.0 && y + side <= 70.0), "{six:?}");
    assert!(stash_paint::sockets(&item("Item Class: Rings"), (70.0, 70.0), 70.0).0.is_empty());
}

#[test]
fn expedition_icons_detonator_and_follow() {
    let mut seed = 1u64;
    let mut image = RgbImage::new(400, 300);
    for p in image.pixels_mut() {
        let n = |base: f64, s: &mut u64| (base + (lcg_next(s) - 0.5) * 60.0).clamp(0.0, 255.0) as u8;
        *p = Rgb([n(130.0, &mut seed), n(105.0, &mut seed), n(60.0, &mut seed)]);
    }
    let drawn = |colour: [u8; 3], mark: (u32, u32, u32, u32)| {
        let mut art = RgbaImage::from_pixel(23, 23, Rgba([0, 0, 0, 0]));
        for y in 0..23u32 {
            for x in 0..23u32 {
                let (dx, dy) = (x as f64 - 11.0, y as f64 - 11.0);
                if dx * dx + dy * dy <= 10.0 * 10.0 {
                    art.put_pixel(x, y, Rgba([colour[0], colour[1], colour[2], 255]));
                }
                if x >= mark.0 && x <= mark.2 && y >= mark.1 && y <= mark.3 {
                    art.put_pixel(x, y, Rgba([0, 0, 0, 255]));
                }
            }
        }
        art
    };
    let paste_rgba = |dst: &mut RgbImage, src: &RgbaImage, cx: i32, cy: i32| {
        let (hx, hy) = (src.width() as i32 / 2, src.height() as i32 / 2);
        for sy in 0..src.height() {
            for sx in 0..src.width() {
                let px = src.get_pixel(sx, sy);
                if px[3] > 128 {
                    let (dx, dy) = (cx - hx + sx as i32, cy - hy + sy as i32);
                    if dx >= 0 && dy >= 0 && (dx as u32) < dst.width() && (dy as u32) < dst.height() {
                        dst.put_pixel(dx as u32, dy as u32, Rgb([px[0], px[1], px[2]]));
                    }
                }
            }
        }
    };
    let cur = drawn([0xff, 0xd0, 0x20], (6, 4, 10, 18));
    let uni = drawn([0xd0, 0x30, 0x10], (4, 9, 18, 13));
    paste_rgba(&mut image, &cur, 100, 80);
    paste_rgba(&mut image, &uni, 300, 200);
    paste_rgba(&mut image, &cur, 200, 250);

    let looks = HashMap::from([("currency".into(), vec![cur]), ("unique".into(), vec![uni])]);
    let mut found: Vec<(String, i32, i32)> = vision::find_icons(&image, &looks, vision::THRESHOLD).into_iter().map(|(k, x, y, _)| (k, x, y)).collect();
    found.sort();
    assert_eq!(found, vec![("currency".into(), 100, 80), ("currency".into(), 200, 250), ("unique".into(), 300, 200)]);

    let learned = HashMap::from([("golden chest".into(), vec![learn(&image, 300, 200)])]);
    let found2: Vec<(String, i32, i32)> = vision::find_icons(&image, &learned, vision::THRESHOLD).into_iter().map(|(k, x, y, _)| (k, x, y)).collect();
    assert_eq!(found2, vec![("golden chest".into(), 300, 200)]);

    // Follow: map moved far on other ground, half covered
    let mut fseed = 5u64;
    let rand_img = |w: u32, h: u32, max: u8, s: &mut u64| {
        let mut out = RgbImage::new(w, h);
        for p in out.pixels_mut() {
            let r = (lcg_next(s) * max as f64) as u8;
            let g = (lcg_next(s) * max as f64) as u8;
            let b = (lcg_next(s) * max as f64) as u8;
            *p = Rgb([r, g, b]);
        }
        out
    };
    let g0 = rand_img(1600, 1000, 120, &mut fseed);
    let g1 = rand_img(1600, 1000, 120, &mut fseed);
    let signs: Vec<(RgbImage, (i32, i32))> = (0..12).map(|n| (rand_img(21, 21, 255, &mut fseed), (600 + 80 * (n % 4) + 5 * n, 300 + 90 * (n / 4)))).collect();
    let render_screen = |moved: (i32, i32), signs: &[(RgbImage, (i32, i32))], ground: &RgbImage, covered: &[usize]| {
        let mut out = ground.clone();
        for (n, (sign, (x, y))) in signs.iter().enumerate() {
            if !covered.contains(&n) {
                imageops::overlay(&mut out, sign, (x - 10 + moved.0) as i64, (y - 10 + moved.1) as i64);
            }
        }
        out
    };
    let places: Vec<(i32, i32)> = signs.iter().map(|(_, p)| *p).collect();
    let mut followed = Follow::new(&render_screen((0, 0), &signs, &g0, &[]), &places);
    let later = render_screen((-210, 135), &signs, &g1, &[0, 3, 5, 6, 10]);
    let found_shift = followed.anywhere(&later).unwrap();
    assert_eq!(found_shift.0, (-210, 135));
    let (chosen, bx) = followed.part((-203, 129), (later.width(), later.height()), 20).unwrap();
    assert!(!chosen.iter().any(|c| [0, 3, 5, 6, 10].contains(c)));
    let crop = imageops::crop_imm(&later, bx.0, bx.1, bx.2, bx.3).to_image();
    let near = followed.near(&crop, (-203, 129), 20, Some(&chosen), (bx.0 as i32, bx.1 as i32)).unwrap();
    assert_eq!(near.0, (-210, 135));
}
