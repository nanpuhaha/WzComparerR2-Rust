//! 화면 확인용 합성 데이터 폴더. 게임 자산 없이 GUI 를 켜 보고 화면을 찍을 때 쓴다.
//!
//! 이름·그림·값은 모두 여기서 지어낸 것이다. 그림은 도형 몇 개로 그린다. 같은 입력이면 늘 같은
//! 바이트가 나온다. 만드는 법: `corpus-builder --demo <폴더>`(옛 버전은 `--demo-old <폴더>`).

use std::path::Path;

use crate::{pkg1_with_summed_images, WzBuilder};

/// 어느 버전의 데이터인가. 두 버전을 견주는 화면을 확인하려고 몇 값과 그림을 다르게 한다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edition {
    Old,
    New,
}

/// 이미지 안 마디 하나.
enum V {
    Int(i32),
    Str(String),
    Vec(i32, i32),
    Dir(Vec<(String, V)>),
    Canvas(Art, Vec<(String, V)>),
}

fn int(v: i32) -> V {
    V::Int(v)
}

fn text(v: &str) -> V {
    V::Str(v.to_owned())
}

fn dir<const N: usize>(children: [(&str, V); N]) -> V {
    V::Dir(named(children))
}

fn named<const N: usize>(children: [(&str, V); N]) -> Vec<(String, V)> {
    children
        .into_iter()
        .map(|(name, v)| (name.to_owned(), v))
        .collect()
}

/// 발밑 가운데가 기준점인 프레임.
fn frame(art: Art, delay: i32) -> V {
    let origin = V::Vec(art.width as i32 / 2, art.height as i32);
    V::Canvas(art, named([("origin", origin), ("delay", int(delay))]))
}

fn write(b: &mut WzBuilder, name: &str, value: &V) {
    match value {
        V::Int(v) => {
            b.value_int(name, *v);
        }
        V::Str(v) => {
            b.value_string(name, v);
        }
        V::Vec(x, y) => {
            b.vector2d(name, *x, *y);
        }
        V::Dir(children) => {
            let at = b.property_begin(name);
            for (name, child) in children {
                write(b, name, child);
            }
            b.property_end(at, children.len());
        }
        V::Canvas(art, props) => {
            b.canvas_plain_with_props(
                name,
                art.width as i32,
                art.height as i32,
                &art.bgra(),
                |sub| {
                    for (name, child) in props {
                        write(sub, name, child);
                    }
                    props.len()
                },
            );
        }
    }
}

fn image(children: Vec<(String, V)>) -> Vec<u8> {
    let mut b = WzBuilder::new();
    let root = b.root_property_begin();
    for (name, child) in &children {
        write(&mut b, name, child);
    }
    b.root_property_end(root, children.len());
    b.into_vec()
}

// ── 그림 ──────────────────────────────────────────────────────────────

/// 도형으로 그리는 RGBA 그림.
#[derive(Clone)]
struct Art {
    width: u32,
    height: u32,
    /// 픽셀마다 R, G, B, A.
    pixels: Vec<[f32; 4]>,
}

type Rgb = [u8; 3];

impl Art {
    fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            pixels: vec![[0.0; 4]; (width * height) as usize],
        }
    }

    /// `inside` 가 참인 곳을 칠한다. 픽셀마다 16 곳을 찍어 가장자리를 부드럽게 한다.
    fn fill(mut self, color: Rgb, alpha: f32, inside: impl Fn(f32, f32) -> bool) -> Self {
        for y in 0..self.height {
            for x in 0..self.width {
                let hits = (0..16)
                    .filter(|i| {
                        let (sx, sy) = ((i % 4) as f32, (i / 4) as f32);
                        inside(x as f32 + (sx + 0.5) / 4.0, y as f32 + (sy + 0.5) / 4.0)
                    })
                    .count();
                if hits == 0 || alpha <= 0.0 {
                    continue;
                }
                let a = alpha * hits as f32 / 16.0;
                let p = &mut self.pixels[(y * self.width + x) as usize];
                let out = a + p[3] * (1.0 - a);
                for (c, &v) in p.iter_mut().zip(&color) {
                    *c = (f32::from(v) * a + *c * (out - a)) / out;
                }
                p[3] = out;
            }
        }
        self
    }

    fn oval(self, color: Rgb, cx: f32, cy: f32, rx: f32, ry: f32) -> Self {
        self.fill(color, 1.0, move |x, y| {
            ((x - cx) / rx).powi(2) + ((y - cy) / ry).powi(2) <= 1.0
        })
    }

    fn rect(self, color: Rgb, x0: f32, y0: f32, x1: f32, y1: f32) -> Self {
        self.fill(color, 1.0, move |x, y| {
            (x0..x1).contains(&x) && (y0..y1).contains(&y)
        })
    }

    fn bgra(&self) -> Vec<u8> {
        self.pixels
            .iter()
            .flat_map(|[r, g, b, a]| [*b, *g, *r, *a * 255.0].map(|v| v.round() as u8))
            .collect()
    }
}

/// 둥근 몸에 눈 둘. `squash` 만큼 눌린다.
fn jelly(body: Rgb, shade: Rgb, size: f32, squash: f32) -> Art {
    let (w, h) = (size * 1.25, size);
    let top = h * squash;
    let cx = w / 2.0;
    let mid = top + (h - top) * 0.55;
    let art = Art::new(w as u32, h as u32)
        .fill(shade, 1.0, move |x, y| {
            let r = if y < mid { mid - top } else { h - mid + 4.0 };
            ((x - cx) / (cx - 1.0)).powi(2) + ((y - mid) / r).powi(2) <= 1.0 && y < h - 1.0
        })
        .fill(body, 1.0, move |x, y| {
            let r = if y < mid { mid - top - 3.0 } else { h - mid };
            ((x - cx) / (cx - 4.0)).powi(2) + ((y - mid) / r).powi(2) <= 1.0 && y < h - 4.0
        });
    let eye = mid + size * 0.02;
    art.oval(
        [255, 255, 255],
        cx - size * 0.3,
        top + size * 0.24,
        size * 0.1,
        size * 0.06,
    )
    .oval(
        [35, 35, 45],
        cx - size * 0.17,
        eye,
        size * 0.055,
        size * 0.085,
    )
    .oval(
        [35, 35, 45],
        cx + size * 0.17,
        eye,
        size * 0.055,
        size * 0.085,
    )
}

fn jelly_mob(body: Rgb, shade: Rgb, size: f32, info: Vec<(String, V)>) -> Vec<u8> {
    let draw = |squash| jelly(body, shade, size, squash);
    image(named([
        ("info", V::Dir(info)),
        (
            "stand",
            dir([
                ("0", frame(draw(0.02), 220)),
                ("1", frame(draw(0.1), 160)),
                ("2", frame(draw(0.16), 220)),
                ("3", frame(draw(0.1), 160)),
            ]),
        ),
        (
            "move",
            dir([
                ("0", frame(draw(0.0), 140)),
                ("1", frame(draw(0.2), 140)),
                ("2", frame(draw(0.06), 140)),
            ]),
        ),
        ("hit1", dir([("0", frame(draw(0.3), 400))])),
        (
            "die1",
            dir([
                ("0", frame(draw(0.4), 150)),
                ("1", frame(draw(0.6), 150)),
                ("2", frame(draw(0.78), 250)),
            ]),
        ),
    ]))
}

fn mob_info(level: i32, hp: i32, exp: i32, attack: i32, speed: i32) -> Vec<(String, V)> {
    named([
        ("level", int(level)),
        ("maxHP", int(hp)),
        ("maxMP", int(10)),
        ("exp", int(exp)),
        ("PADamage", int(attack)),
        ("PDRate", int(10)),
        ("MDRate", int(10)),
        ("speed", int(speed)),
        ("bodyAttack", int(1)),
    ])
}

fn mobs(edition: Edition) -> Vec<u8> {
    let new = edition == Edition::New;
    let green = jelly_mob(
        [126, 200, 92],
        [66, 138, 60],
        44.0,
        mob_info(3, if new { 48 } else { 40 }, 5, 8, -40),
    );
    let blue = jelly_mob(
        if new { [104, 170, 236] } else { [90, 120, 200] },
        [48, 92, 170],
        54.0,
        mob_info(8, 120, 14, 18, -30),
    );
    let red = jelly_mob(
        [236, 132, 104],
        [168, 66, 52],
        70.0,
        mob_info(15, 420, 42, 35, -20),
    );
    let mut images: Vec<(&str, &[u8])> = vec![("0100100.img", &green), ("0100101.img", &blue)];
    if new {
        images.push(("0100102.img", &red));
    }
    pkg1_with_summed_images(&images)
}

fn npcs() -> Vec<u8> {
    let acorn = Art::new(46, 58)
        .oval([150, 98, 52], 23.0, 36.0, 17.0, 20.0)
        .oval([196, 142, 86], 23.0, 38.0, 13.0, 16.0)
        .oval([104, 66, 36], 23.0, 20.0, 20.0, 12.0)
        .rect([104, 66, 36], 20.0, 2.0, 26.0, 12.0)
        .oval([35, 30, 30], 17.0, 36.0, 2.2, 3.4)
        .oval([35, 30, 30], 29.0, 36.0, 2.2, 3.4);
    let body = image(named([
        ("info", dir([("shop", int(1))])),
        ("stand", dir([("0", frame(acorn, 300))])),
    ]));
    pkg1_with_summed_images(&[("1002000.img", &body)])
}

/// 가운데서 퍼지는 고리. `t` 는 0~1.
fn slash(t: f32) -> Art {
    let (w, h) = (260.0, 120.0);
    Art::new(w as u32, h as u32)
        .fill([255, 214, 92], 0.9 * (1.0 - t * 0.7), move |x, y| {
            let d = ((x - 130.0) / 128.0).powi(2) + ((y - 62.0) / 56.0).powi(2);
            let outer = (0.25 + t * 0.75).powi(2);
            d <= outer && d >= outer * 0.55 && x > 130.0 - 128.0 * (1.0 - t)
        })
        .fill([255, 255, 255], 0.85 * (1.0 - t), move |x, y| {
            let d = ((x - 130.0) / 128.0).powi(2) + ((y - 62.0) / 56.0).powi(2);
            let outer = (0.22 + t * 0.72).powi(2);
            d <= outer && d >= outer * 0.8
        })
}

fn icon(background: Rgb, mark: Rgb, kind: u8) -> Art {
    let art = Art::new(32, 32)
        .rect(background, 1.0, 1.0, 31.0, 31.0)
        .rect([255, 255, 255], 2.0, 2.0, 30.0, 4.0);
    match kind {
        0 => art.fill(mark, 1.0, |x, y| {
            ((x - y).abs() < 3.5) && (6.0..27.0).contains(&x)
        }),
        _ => art.oval(mark, 16.0, 17.0, 9.0, 10.0),
    }
}

fn skills(edition: Edition) -> Vec<u8> {
    let new = edition == Edition::New;
    let effect = |steps: usize| {
        V::Dir(
            (0..steps)
                .map(|i| {
                    let art = slash(i as f32 / (steps - 1) as f32);
                    let origin = V::Vec(130, 100);
                    (
                        i.to_string(),
                        V::Canvas(art, named([("origin", origin), ("delay", int(90))])),
                    )
                })
                .collect(),
        )
    };
    let wide = dir([
        ("icon", frame(icon([190, 70, 50], [255, 226, 130], 0), 0)),
        ("effect", effect(6)),
        ("hit", dir([("0", effect(3))])),
        (
            "common",
            dir([
                ("maxLevel", int(20)),
                ("mpCon", text("6+2*u(x/5)")),
                ("damage", text(if new { "120+6*x" } else { "110+5*x" })),
                ("mobCount", int(if new { 8 } else { 6 })),
                ("attackCount", int(2)),
                ("lt", V::Vec(-210, -110)),
                ("rb", V::Vec(-10, 10)),
            ]),
        ),
    ]);
    let guard = dir([
        ("icon", frame(icon([60, 100, 170], [214, 232, 255], 1), 0)),
        (
            "common",
            dir([
                ("maxLevel", int(10)),
                ("mpCon", int(12)),
                ("time", text("60+12*x")),
                ("pdd", text("20*x")),
            ]),
        ),
    ]);
    let body = image(vec![(
        "skill".to_owned(),
        dir([("1001003", guard), ("1001005", wide)]),
    )]);
    pkg1_with_summed_images(&[("100.img", &body)])
}

fn gear(art: Art, slot: &str, stats: Vec<(String, V)>) -> Vec<u8> {
    let mut info = named([
        ("icon", frame(art.clone(), 0)),
        ("iconRaw", frame(art, 0)),
        ("islot", text(slot)),
        ("vslot", text(slot)),
    ]);
    info.extend(stats);
    image(vec![("info".to_owned(), V::Dir(info))])
}

fn sword() -> Art {
    Art::new(34, 34)
        .fill([120, 76, 40], 1.0, |x, y| {
            (x + y - 34.0).abs() < 4.0 && (2.0..15.0).contains(&x)
        })
        .fill([208, 166, 104], 1.0, |x, y| {
            (x + y - 34.0).abs() < 3.0 && (10.0..32.0).contains(&x)
        })
        .fill([90, 56, 30], 1.0, |x, y| {
            (x - y + 12.0).abs() < 3.0 && (4.0..19.0).contains(&x)
        })
}

fn leaf_hat() -> Art {
    Art::new(36, 28)
        .oval([64, 132, 62], 18.0, 20.0, 17.0, 7.0)
        .oval([120, 190, 88], 18.0, 14.0, 12.0, 11.0)
        .rect([64, 132, 62], 17.0, 2.0, 20.0, 10.0)
}

fn potion(liquid: Rgb) -> Art {
    Art::new(28, 32)
        .oval([222, 234, 242], 14.0, 20.0, 12.0, 11.0)
        .oval(liquid, 14.0, 22.0, 10.0, 8.0)
        .rect([222, 234, 242], 10.0, 4.0, 18.0, 12.0)
        .rect([150, 104, 62], 9.0, 1.0, 19.0, 6.0)
}

fn consumes(edition: Edition) -> Vec<u8> {
    let item = |art: Art, price: i32, hp: i32| {
        dir([
            (
                "info",
                dir([
                    ("icon", frame(art, 0)),
                    ("price", int(price)),
                    ("slotMax", int(300)),
                ]),
            ),
            ("spec", dir([("hp", int(hp))])),
        ])
    };
    let price = if edition == Edition::New { 60 } else { 50 };
    let body = image(named([
        ("02000000", item(potion([222, 70, 66]), price, 50)),
        ("02000001", item(potion([74, 124, 226]), 120, 0)),
    ]));
    pkg1_with_summed_images(&[("0200.img", &body)])
}

// ── 맵 ────────────────────────────────────────────────────────────────

const GROUND: i32 = 400;

/// 생명체 하나: (종류, ID, x, y, 움직이는 폭).
type Life = (&'static str, &'static str, i32, i32, i32);

struct Field<'a> {
    lifes: &'a [Life],
    /// 떠 있는 발판: (왼쪽 x, y, 타일 수).
    ledges: &'a [(i32, i32, i32)],
    trees: &'a [i32],
    /// (이름, x, 갈 맵, 갈 포탈).
    portals: &'a [(&'a str, i32, i32, &'a str)],
    town: bool,
}

/// 맵 이미지를 만든다. `linked` 가 있으면 미니맵 그림이 `_Canvas` 팩의 그 이미지를 가리킨다.
fn field(linked: Option<&str>, f: &Field<'_>) -> Vec<u8> {
    const LEFT: i32 = -900;
    const RIGHT: i32 = 900;
    let numbered = |v: Vec<V>| {
        V::Dir(
            v.into_iter()
                .enumerate()
                .map(|(i, v)| (i.to_string(), v))
                .collect(),
        )
    };
    let back = |no: &str, y: i32, rx: i32, kind: i32| {
        dir([
            ("bS", text("demoSky")),
            ("ani", int(0)),
            ("no", text(no)),
            ("x", int(0)),
            ("y", int(y)),
            ("rx", int(rx)),
            ("ry", int(-100)),
            ("type", int(kind)),
            ("a", int(255)),
        ])
    };
    let tile = |no: &str, x: i32, y: i32| {
        dir([
            ("u", text("bsc")),
            ("no", text(no)),
            ("x", int(x)),
            ("y", int(y)),
        ])
    };
    let mut tiles = Vec::new();
    for x in (LEFT..RIGHT).step_by(90) {
        tiles.push(tile("0", x, GROUND));
        tiles.push(tile("1", x, GROUND + 60));
        tiles.push(tile("1", x, GROUND + 120));
    }
    let mut holds = vec![(LEFT, GROUND, RIGHT, GROUND)];
    for &(x, y, n) in f.ledges {
        for i in 0..n {
            tiles.push(tile("0", x + i * 90, y));
        }
        holds.push((x, y, x + n * 90, y));
    }
    let trees = f
        .trees
        .iter()
        .map(|&x| {
            dir([
                ("oS", text("demoObj")),
                ("l0", text("nature")),
                ("l1", text("tree")),
                ("l2", text("0")),
                ("x", int(x)),
                ("y", int(GROUND + 6)),
                ("z", int(0)),
            ])
        })
        .collect();
    let footholds = V::Dir(
        holds
            .iter()
            .enumerate()
            .map(|(i, &(x1, y1, x2, y2))| {
                (
                    (i + 1).to_string(),
                    dir([
                        ("x1", int(x1)),
                        ("y1", int(y1)),
                        ("x2", int(x2)),
                        ("y2", int(y2)),
                        ("prev", int(0)),
                        ("next", int(0)),
                    ]),
                )
            })
            .collect(),
    );
    let lifes = f
        .lifes
        .iter()
        .map(|&(kind, id, x, y, range)| {
            let hold = holds
                .iter()
                .position(|&(x1, hy, x2, _)| hy == y && (x1..=x2).contains(&x))
                .map_or(1, |i| i as i32 + 1);
            dir([
                ("type", text(kind)),
                ("id", text(id)),
                ("x", int(x)),
                ("y", int(y)),
                ("cy", int(y)),
                ("fh", int(hold)),
                ("rx0", int(x - range)),
                ("rx1", int(x + range)),
                ("mobTime", int(0)),
            ])
        })
        .collect();
    let portals = f
        .portals
        .iter()
        .map(|&(name, x, map, to)| {
            dir([
                ("pn", text(name)),
                ("pt", int(2)),
                ("x", int(x)),
                ("y", int(GROUND)),
                ("tm", int(map)),
                ("tn", text(to)),
            ])
        })
        .collect();
    let mini = Art::new(150, 62)
        .rect([178, 214, 236], 0.0, 0.0, 150.0, 62.0)
        .rect([110, 176, 90], 0.0, 47.0, 150.0, 62.0);
    image(named([
        (
            "info",
            dir([
                ("town", int(i32::from(f.town))),
                ("returnMap", int(100_000_000)),
                ("VRLeft", int(LEFT)),
                ("VRTop", int(-200)),
                ("VRRight", int(RIGHT)),
                ("VRBottom", int(GROUND + 160)),
            ]),
        ),
        (
            "back",
            numbered(vec![back("0", 0, -100, 3), back("1", 300, -60, 1)]),
        ),
        (
            "0",
            dir([
                ("info", dir([("tS", text("demoGround"))])),
                ("tile", numbered(tiles)),
                ("obj", numbered(trees)),
            ]),
        ),
        ("foothold", dir([("0", dir([("0", footholds)]))])),
        ("life", numbered(lifes)),
        ("portal", numbered(portals)),
        (
            "miniMap",
            dir([
                (
                    "canvas",
                    V::Canvas(
                        mini,
                        // 요즘 클라이언트처럼 픽셀은 `_Canvas` 팩의 같은 경로에 있다.
                        linked
                            .map(|name| {
                                let to = format!("Map/Map/Map1/_Canvas/{name}/miniMap/canvas");
                                ("_outlink".to_owned(), V::Str(to))
                            })
                            .into_iter()
                            .collect(),
                    ),
                ),
                ("width", int(RIGHT - LEFT)),
                ("height", int(760)),
                ("centerX", int(-LEFT)),
                ("centerY", int(200)),
                ("mag", int(4)),
            ]),
        ),
    ]))
}

/// 맵 셋. `canvas` 는 `_Canvas` 팩에 넣을, 그림이 든 쪽이다.
fn maps(edition: Edition, canvas: bool) -> Vec<u8> {
    let link = |name| (!canvas).then_some(name);
    let new = edition == Edition::New;
    let town = field(
        link("100000000.img"),
        &Field {
            lifes: &[("n", "1002000", -60, GROUND, 0)],
            ledges: &[(180, 260, 3)],
            trees: &[-620, -300, 420, 700],
            portals: &[("east", 820, 100_000_100, "west")],
            town: true,
        },
    );
    let mut meadow_lifes: Vec<Life> = vec![
        ("m", "0100100", -640, GROUND, 120),
        ("m", "0100100", -380, GROUND, 120),
        ("m", "0100100", -120, GROUND, 120),
        ("m", "0100100", 150, GROUND, 120),
        ("m", "0100101", 420, GROUND, 140),
        ("m", "0100101", 660, GROUND, 140),
        ("m", "0100101", -290, 240, 80),
        ("m", "0100100", 240, 180, 100),
    ];
    if new {
        meadow_lifes.push(("m", "0100102", 60, GROUND, 200));
    }
    // 언덕은 새 버전에만 있다.
    let mut meadow_portals = vec![("west", -820, 100_000_000, "east")];
    if new {
        meadow_portals.push(("east", 820, 100_000_200, "west"));
    }
    let meadow = field(
        link("100000100.img"),
        &Field {
            lifes: &meadow_lifes,
            ledges: &[(-380, 240, 2), (120, 180, 3)],
            trees: &[-760, -200, 520],
            portals: &meadow_portals,
            town: false,
        },
    );
    let hill = field(
        link("100000200.img"),
        &Field {
            lifes: &[
                ("m", "0100101", -500, GROUND, 140),
                ("m", "0100101", -100, GROUND, 140),
                ("m", "0100102", 300, GROUND, 160),
                ("m", "0100102", 120, 220, 90),
            ],
            ledges: &[(30, 220, 2)],
            trees: &[-320, 640],
            portals: &[("west", -820, 100_000_100, "east")],
            town: false,
        },
    );
    let mut images: Vec<(&str, &[u8])> = vec![("100000000.img", &town), ("100000100.img", &meadow)];
    if new {
        images.push(("100000200.img", &hill));
    }
    pkg1_with_summed_images(&images)
}

fn tile_set() -> Vec<u8> {
    let corner = |art: Art| V::Canvas(art, named([("origin", V::Vec(0, 0)), ("z", int(0))]));
    let grass = Art::new(90, 60)
        .rect([158, 112, 72], 0.0, 8.0, 90.0, 60.0)
        .rect([132, 90, 56], 0.0, 30.0, 90.0, 33.0)
        .rect([104, 178, 84], 0.0, 0.0, 90.0, 13.0)
        .rect([146, 214, 112], 0.0, 0.0, 90.0, 5.0)
        .oval([104, 178, 84], 20.0, 13.0, 12.0, 6.0)
        .oval([104, 178, 84], 62.0, 13.0, 16.0, 7.0);
    let soil = Art::new(90, 60)
        .rect([146, 102, 66], 0.0, 0.0, 90.0, 60.0)
        .oval([126, 86, 54], 24.0, 22.0, 9.0, 6.0)
        .oval([126, 86, 54], 66.0, 42.0, 11.0, 7.0);
    let body = image(vec![(
        "bsc".to_owned(),
        dir([("0", corner(grass)), ("1", corner(soil))]),
    )]);
    pkg1_with_summed_images(&[("demoGround.img", &body)])
}

fn object_set() -> Vec<u8> {
    let tree = Art::new(150, 210)
        .rect([122, 80, 46], 65.0, 110.0, 85.0, 210.0)
        .oval([70, 140, 74], 75.0, 80.0, 68.0, 66.0)
        .oval([104, 178, 92], 62.0, 66.0, 48.0, 44.0)
        .oval([146, 206, 116], 50.0, 52.0, 20.0, 16.0);
    let body = image(vec![(
        "nature".to_owned(),
        dir([("tree", dir([("0", dir([("0", frame(tree, 0))]))]))]),
    )]);
    pkg1_with_summed_images(&[("demoObj.img", &body)])
}

fn backdrops() -> Vec<u8> {
    let sky = Art::new(64, 64).rect([190, 226, 244], 0.0, 0.0, 64.0, 64.0);
    let hills = Art::new(480, 200)
        .oval([168, 208, 196], 120.0, 210.0, 190.0, 150.0)
        .oval([150, 196, 178], 380.0, 220.0, 170.0, 130.0);
    let body = image(vec![(
        "back".to_owned(),
        dir([("0", frame(sky, 0)), ("1", frame(hills, 0))]),
    )]);
    pkg1_with_summed_images(&[("demoSky.img", &body)])
}

fn map_helper() -> Vec<u8> {
    let gate = |t: f32| {
        Art::new(70, 120)
            .fill([120, 190, 255], 0.35 + 0.2 * t, |x, y| {
                ((x - 35.0) / 32.0).powi(2) + ((y - 66.0) / 54.0).powi(2) <= 1.0
            })
            .fill([255, 255, 255], 0.6, move |x, y| {
                let d = ((x - 35.0) / 32.0).powi(2) + ((y - 66.0) / 54.0).powi(2);
                let r = 0.35 + 0.5 * t;
                d <= r && d >= r - 0.12
            })
    };
    let pv = dir([
        ("0", frame(gate(0.0), 160)),
        ("1", frame(gate(0.35), 160)),
        ("2", frame(gate(0.7), 160)),
        ("3", frame(gate(1.0), 160)),
    ]);
    let body = image(vec![(
        "portal".to_owned(),
        dir([("game", dir([("pv", dir([("default", pv)]))]))]),
    )]);
    pkg1_with_summed_images(&[("MapHelper.img", &body)])
}

fn strings(edition: Edition) -> Vec<u8> {
    let name = |v: &str| dir([("name", text(v))]);
    let described = |v: &str, desc: &str| dir([("name", text(v)), ("desc", text(desc))]);
    let mob = image(named([
        ("100100", name("풀잎 젤리")),
        ("100101", name("파랑 젤리")),
        ("100102", name("노을 젤리")),
    ]));
    let npc = image(named([("1002000", name("길잡이 도토리"))]));
    let place =
        |street: &str, name: &str| dir([("streetName", text(street)), ("mapName", text(name))]);
    let map = image(vec![(
        "demo".to_owned(),
        dir([
            ("100000000", place("견본 길", "견본 마을")),
            ("100000100", place("견본 길", "젤리 들판")),
            ("100000200", place("견본 길", "노을 언덕")),
        ]),
    )]);
    let hits = if edition == Edition::New { 8 } else { 6 };
    let skill = image(named([
        (
            "1001003",
            described("단단한 몸", "잠깐 동안 방어력을 올린다."),
        ),
        (
            "1001005",
            described(
                "넓게 베기",
                &format!("앞에 있는 적 {hits}마리까지 두 번 벤다."),
            ),
        ),
    ]));
    let eqp = image(vec![(
        "Eqp".to_owned(),
        dir([
            (
                "Weapon",
                dir([(
                    "1302000",
                    described("견본 나무 검", "가벼운 나무로 깎은 검."),
                )]),
            ),
            (
                "Cap",
                dir([("1002001", described("잎사귀 모자", "넓은 잎을 엮은 모자."))]),
            ),
        ]),
    )]);
    let consume = image(named([
        ("2000000", described("빨간 견본 물약", "HP 를 50 되돌린다.")),
        ("2000001", described("파란 견본 물약", "MP 를 50 되돌린다.")),
    ]));
    pkg1_with_summed_images(&[
        ("Mob.img", &mob),
        ("Npc.img", &npc),
        ("Map.img", &map),
        ("Skill.img", &skill),
        ("Eqp.img", &eqp),
        ("Consume.img", &consume),
    ])
}

fn etc() -> Vec<u8> {
    let at = |maps: &[i32]| {
        V::Dir(
            maps.iter()
                .enumerate()
                .map(|(i, map)| (i.to_string(), int(*map)))
                .collect(),
        )
    };
    let locations = image(named([
        ("100100", at(&[100_000_100])),
        ("100101", at(&[100_000_100, 100_000_200])),
        ("100102", at(&[100_000_200, 100_000_100])),
    ]));
    pkg1_with_summed_images(&[("MobLocation.img", &locations)])
}

/// 데이터 폴더의 파일: (폴더, 이름, 내용).
#[must_use]
pub fn files(edition: Edition) -> Vec<(&'static str, &'static str, Vec<u8>)> {
    let weapon = gear(
        sword(),
        "Wp",
        named([
            ("reqLevel", int(10)),
            ("incPAD", int(if edition == Edition::New { 17 } else { 15 })),
            ("attackSpeed", int(6)),
            ("tuc", int(7)),
            ("price", int(1500)),
        ]),
    );
    let cap = gear(
        leaf_hat(),
        "Cp",
        named([
            ("reqLevel", int(5)),
            ("incPDD", int(6)),
            ("incDEX", int(1)),
            ("tuc", int(7)),
            ("price", int(800)),
        ]),
    );
    vec![
        ("Mob", "Mob_000.wz", mobs(edition)),
        ("Npc", "Npc_000.wz", npcs()),
        ("Skill", "Skill_000.wz", skills(edition)),
        // GUI 의 스킬 이펙트·타일·오브젝트는 요즘 클라이언트처럼 `_Canvas` 팩에서 찾는다.
        ("Skill/_Canvas", "_Canvas_000.wz", skills(edition)),
        (
            "Character/Weapon",
            "Weapon_000.wz",
            pkg1_with_summed_images(&[("01302000.img", &weapon)]),
        ),
        (
            "Character/Cap",
            "Cap_000.wz",
            pkg1_with_summed_images(&[("01002001.img", &cap)]),
        ),
        ("Item/Consume", "Consume_000.wz", consumes(edition)),
        ("Map", "Map_000.wz", map_helper()),
        ("Map/Map/Map1", "Map1_000.wz", maps(edition, false)),
        ("Map/Tile", "Tile_000.wz", tile_set()),
        ("Map/Obj", "Obj_000.wz", object_set()),
        ("Map/Back", "Back_000.wz", backdrops()),
        (
            "Map/Map/Map1/_Canvas",
            "_Canvas_000.wz",
            maps(edition, true),
        ),
        ("Map/Tile/_Canvas", "_Canvas_000.wz", tile_set()),
        ("Map/Obj/_Canvas", "_Canvas_000.wz", object_set()),
        ("String", "String_000.wz", strings(edition)),
        ("Etc", "Etc_000.wz", etc()),
    ]
}

/// 이 도구가 만든 폴더라는 표식. 있으면 다시 만들 때 덮어써도 된다.
const MARKER: &str = "corpus-builder-demo.txt";

/// 데이터 폴더를 만든다. 파일 이름이 실제 게임 데이터와 같으므로, 비어 있거나 전에 이 도구가 만든
/// 폴더에만 쓴다.
///
/// # Errors
///
/// 다른 것이 든 폴더면 [`std::io::ErrorKind::AlreadyExists`]. 폴더를 만들거나 파일을 쓰지 못하면 그 오류.
pub fn write_data_root(root: &Path, edition: Edition) -> std::io::Result<()> {
    std::fs::create_dir_all(root)?;
    let marker = root.join(MARKER);
    if !marker.is_file() && std::fs::read_dir(root)?.next().is_some() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            format!(
                "비어 있지 않은 폴더에는 쓰지 않는다(게임 데이터와 파일 이름이 같다): {}",
                root.display()
            ),
        ));
    }
    std::fs::write(&marker, "corpus-builder --demo 가 만든 합성 데이터다.\n")?;
    for (folder, name, bytes) in files(edition) {
        let folder = root.join(folder);
        std::fs::create_dir_all(&folder)?;
        std::fs::write(folder.join(name), bytes)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 비어 있거나 이 도구가 만든 폴더에만 쓴다. 다른 폴더의 파일은 건드리지 않는다.
    #[test]
    fn only_an_empty_or_demo_folder_is_written() {
        let dir = std::env::temp_dir().join(format!("wz-demo-{}", std::process::id()));
        let root = dir.join("Data");
        write_data_root(&root, Edition::Old).unwrap();
        write_data_root(&root, Edition::New).unwrap();
        let mob = std::fs::read(root.join("Mob/Mob_000.wz")).unwrap();
        assert_eq!(mob, mobs(Edition::New));

        let game = dir.join("Game");
        std::fs::create_dir_all(game.join("Mob")).unwrap();
        std::fs::write(game.join("Mob/Mob_000.wz"), b"keep").unwrap();
        let err = write_data_root(&game, Edition::New).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read(game.join("Mob/Mob_000.wz")).unwrap(), b"keep");
        assert_eq!(std::fs::read_dir(&game).unwrap().count(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn every_file_reads_back_and_is_deterministic() {
        for edition in [Edition::Old, Edition::New] {
            let first = files(edition);
            let second = files(edition);
            for ((folder, name, bytes), (_, _, again)) in first.iter().zip(&second) {
                assert_eq!(bytes, again, "{folder}/{name}");
                let archive = {
                    let source = wz_pool::MemorySource::new(bytes.clone());
                    wz_core::WzArchive::open_source(std::sync::Arc::new(source), 0)
                        .unwrap_or_else(|err| panic!("{folder}/{name}: {err}"))
                };
                let tree = archive.read_tree().unwrap();
                assert!(!tree.root.entries.is_empty(), "{folder}/{name}");
                for entry in &tree.root.entries {
                    archive.parse_image_at(entry.offset.unwrap()).unwrap();
                }
            }
        }
    }
}
