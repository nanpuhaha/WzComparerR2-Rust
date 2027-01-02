//! 도감의 자료실: 이름으로 찾기, 대상의 설명과 그림, 원본 파일 자리.
//!
//! 읽는 일은 모두 뒤 스레드에서 [`AppOps::call`] 로 하고, UI 스레드는 매 프레임 [`Library::poll`] 로
//! 받는다. 그래서 같은 대상을 여러 칸이 보여 줘도 한 번만 읽는다. 데이터 폴더가 바뀌면 모두 버린다.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use crossbeam_channel::{Receiver, Sender};
use serde_json::{json, Value};

use crate::app_ops::AppOps;
use crate::kinds::{self, Detail, Kind, Reader, KINDS};

/// 종류마다 받는 찾은 것의 최대 수(`string.lookup` 상한).
const HITS_PER_KIND: usize = 1000;
/// 이어진 것 묶음 하나에서 이름을 찾아 보이는 수.
const LINKS_SHOWN: usize = 60;
/// 움직이는 그림 하나가 쓰는 픽셀 상한(RGBA 로 약 100MB). 넘으면 앞부분만 보인다.
const CLIP_PIXELS: usize = 25_000_000;
/// 들고 있는 그림 수.
const STILLS_KEPT: usize = 400;
const CLIPS_KEPT: usize = 6;
/// 그림을 푸는 스레드 수.
const PAINTERS: usize = 3;

/// 고른 대상 하나(`string.lookup` 의 한 줄).
#[derive(Clone)]
pub struct Subject {
    pub kind: &'static Kind,
    pub id: i32,
    pub name: String,
    /// 맵의 거리 이름.
    pub street: Option<String>,
    /// 이름표의 설명(꾸밈 표시를 벗긴 것).
    pub desc: Option<String>,
    /// `String` 안 위치. 대상 마디의 자리를 여기서 정한다.
    pub full_path: String,
    /// 이미 아는 대상 마디의 가상 경로. 이름표에 없거나 자리가 어긋난 대상에 쓴다.
    pub at: Option<String>,
}

/// 대상을 가리키는 열쇠: 종류와 ID.
pub type Key = (&'static str, i32);

impl Subject {
    pub fn key(&self) -> Key {
        (self.kind.id, self.id)
    }

    fn from_match(m: &Value) -> Option<Self> {
        let text = |key: &str| m[key].as_str().filter(|s| !s.is_empty()).map(str::to_owned);
        let map_name = text("map_name");
        Some(Self {
            kind: kinds::find(m["kind"].as_str()?)?,
            id: i32::try_from(m["id"].as_i64()?).ok()?,
            name: map_name.or_else(|| text("name"))?,
            street: text("street_name"),
            desc: text("desc").map(|d| kinds::plain(&d)),
            full_path: text("full_path").unwrap_or_default(),
            at: None,
        })
    }
}

impl std::fmt::Debug for Subject {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{} {}", self.kind.id, self.id, self.name)
    }
}

impl PartialEq for Subject {
    fn eq(&self, other: &Self) -> bool {
        self.key() == other.key()
    }
}

/// 이어진 것의 묶음. 이름까지 찾아 둔 것.
#[derive(Debug, Clone)]
pub struct Links {
    pub title: &'static str,
    pub subjects: Vec<Subject>,
    /// 보이지 않은 나머지 수.
    pub more: usize,
}

/// 대상 하나에서 읽은 것.
#[derive(Debug, Default)]
pub struct Page {
    /// 대상 마디의 가상 경로.
    pub path: Option<String>,
    /// 움직이는 그림이 있는 마디의 이름(`stand`, `hit/0`)과 가상 경로.
    pub clips: Vec<(String, String)>,
    pub detail: Detail,
    pub links: Vec<Links>,
    /// 아직 읽는 중.
    pub loading: bool,
    pub error: Option<String>,
}

/// 파일 안 마디 하나: 파일과 트리 경로(`/0100100.img/stand`).
pub type Spot = (PathBuf, String);

/// 작업대에서 고른 마디를 읽은 것.
#[derive(Debug, Default)]
pub struct Raw {
    /// 마디 자신의 값.
    pub value: Option<String>,
    /// 자식의 이름과 값.
    pub rows: Vec<(String, String)>,
    /// 자식이 너무 많아 보이지 않은 수.
    pub more: usize,
    /// 움직이는 그림이 있는 마디의 이름과 경로. 고른 마디 자신이면 이름이 비어 있다.
    pub clips: Vec<(String, String)>,
    /// 움직이지 않는 그림이 있는 마디의 경로.
    pub still: Option<String>,
    pub loading: bool,
    pub error: Option<String>,
}

/// 그림 하나를 가리키는 열쇠.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ArtKey {
    /// 파일 안 마디의 그림 한 장.
    RawStill(Spot),
    /// 파일 안 마디의 움직이는 그림.
    RawClip(Spot),
    /// 대상의 그림 한 장. 자리를 알고 찾은 것과 모르고 찾은 것은 다르다([`Subject::at`]).
    Still(Key, Option<String>),
    /// 움직이는 그림(마디의 가상 경로).
    Clip(String),
    /// 게임 안 설명창.
    Window(Key, Option<String>),
}

/// 풀어 둔 그림.
pub struct Art {
    frames: Vec<(egui::TextureHandle, u32)>,
    pub size: egui::Vec2,
    /// 너무 커서 앞부분만 풀었다.
    pub cut: bool,
}

impl Art {
    /// `time` 초에 보일 프레임과, 다음 프레임까지 남은 시간(한 장이면 `None`).
    pub fn frame_at(&self, time: f64) -> Option<(&egui::TextureHandle, Option<f64>)> {
        let total: f64 = self.frames.iter().map(|(_, ms)| f64::from(*ms)).sum();
        if self.frames.len() < 2 || total <= 0.0 {
            return self.frames.first().map(|(t, _)| (t, None));
        }
        let mut at = (time * 1000.0) % total;
        for (texture, ms) in &self.frames {
            if at < f64::from(*ms) {
                return Some((texture, Some((f64::from(*ms) - at) / 1000.0)));
            }
            at -= f64::from(*ms);
        }
        self.frames.last().map(|(t, _)| (t, None))
    }
}

/// 그림의 상태.
pub enum ArtState {
    Loading,
    /// 그림이 없거나 읽지 못했다. 까닭.
    Missing(String),
    Ready(Art),
}

struct Slot {
    state: ArtState,
    /// 마지막으로 쓴 때([`Library::tick`]).
    used: u64,
}

struct Picture {
    size: [usize; 2],
    frames: Vec<(Vec<u8>, u32)>,
    cut: bool,
}

/// 원본 마디가 든 파일과 그 안 트리 경로.
pub type Located = (PathBuf, String);

enum Done {
    Hits {
        asked: Asked,
        result: Result<(Vec<Subject>, bool), String>,
    },
    Where {
        key: Key,
        path: String,
        clips: Vec<(String, String)>,
    },
    Detail {
        key: Key,
        result: Result<(Detail, Vec<Links>), String>,
    },
    Art {
        key: ArtKey,
        result: Result<Picture, String>,
    },
    Raw {
        spot: Spot,
        raw: Raw,
    },
    Named {
        key: Key,
        subject: Option<Subject>,
    },
    /// 몇 번째로 물은 자리인지와 그 결과.
    Located(u64, Result<Located, String>),
    Saved {
        out: PathBuf,
        result: Result<(), String>,
    },
}

/// 찾은 말과 종류.
type Asked = (String, Option<&'static str>);
type Job = Box<dyn FnOnce() + Send>;

pub struct Library {
    ops: AppOps,
    root: Option<PathBuf>,
    /// 데이터 폴더가 바뀔 때마다 는다. 앞 폴더에서 늦게 온 결과를 버린다.
    generation: Arc<AtomicU64>,
    tx: Sender<(u64, Done)>,
    rx: Receiver<(u64, Done)>,
    painters: Option<Sender<Job>>,
    waker: Option<egui::Context>,

    /// 찾는 말. 모든 화면이 함께 쓴다.
    pub query: String,
    /// 찾는 종류. 없으면 모두.
    pub kind: Option<&'static str>,
    /// 지금 찾는 중인 것.
    asking: Option<Asked>,
    /// [`Self::hits`] 가 답인 것.
    answered: Option<Asked>,
    pub hits: Vec<Subject>,
    /// 더 있지만 다 받지 못했다.
    pub truncated: bool,
    pub search_error: Option<String>,

    pages: HashMap<Key, Page>,
    /// 마지막으로 본 파일 안 마디.
    raw: Option<(Spot, Raw)>,
    /// 이름표에서 따로 찾은 대상. 찾는 중이거나 없으면 `None`.
    named: HashMap<Key, Option<Subject>>,
    art: HashMap<ArtKey, Slot>,
    tick: u64,
    /// 원본 자리를 찾은 결과. 부르는 쪽이 꺼내 간다.
    pub located: Option<Result<Located, String>>,
    pub locating: bool,
    /// 자리를 물은 횟수. 늦게 온 앞의 답을 거른다.
    seek: u64,
    /// 저장을 끝낸 결과. 부르는 쪽이 꺼내 간다.
    pub saved: Option<(PathBuf, Result<(), String>)>,
}

impl Default for Library {
    fn default() -> Self {
        let (tx, rx) = crossbeam_channel::unbounded();
        Self {
            ops: AppOps::default(),
            root: None,
            generation: Arc::default(),
            tx,
            rx,
            painters: None,
            waker: None,
            query: String::new(),
            kind: None,
            asking: None,
            answered: None,
            hits: Vec::new(),
            truncated: false,
            search_error: None,
            pages: HashMap::new(),
            raw: None,
            named: HashMap::new(),
            art: HashMap::new(),
            tick: 0,
            located: None,
            locating: false,
            seek: 0,
            saved: None,
        }
    }
}

impl Library {
    /// 데이터 폴더.
    pub fn root(&self) -> Option<&Path> {
        self.root.as_deref()
    }

    /// 데이터 폴더가 없어도 파일 안 마디는 읽으므로, 읽는 통로를 먼저 맞춘다.
    pub fn share(&mut self, ops: &AppOps) {
        self.ops = ops.clone();
    }

    /// 데이터 폴더를 맞춘다. 바뀌면 앞 폴더에서 읽은 것을 모두 버린다.
    pub fn set_root(&mut self, ops: &AppOps, root: Option<PathBuf>) {
        if self.root == root {
            return;
        }
        self.share(ops);
        self.root = root;
        self.refresh();
    }

    /// 읽어 둔 것을 버리고 데이터 폴더에서 다시 읽는다. 찾는 말은 그대로다.
    pub fn refresh(&mut self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
        self.asking = None;
        self.answered = None;
        self.hits.clear();
        self.truncated = false;
        self.search_error = None;
        self.pages.clear();
        self.raw = None;
        self.named.clear();
        self.art.clear();
        self.located = None;
        self.locating = false;
    }

    /// 뒤 스레드가 끝낸 일을 받고, 찾는 말이 바뀌었으면 찾기 시작한다. 매 프레임 부른다.
    pub fn poll(&mut self, ctx: &egui::Context) {
        if self.waker.is_none() {
            self.waker = Some(ctx.clone());
        }
        self.tick += 1;
        while let Ok((generation, done)) = self.rx.try_recv() {
            // 저장한 결과는 그사이 데이터 폴더가 바뀌어도 알린다.
            let saved = matches!(done, Done::Saved { .. });
            if saved || generation == self.generation.load(Ordering::SeqCst) {
                self.take(ctx, done);
            }
        }
        self.search();
        self.forget_old_art();
    }

    fn take(&mut self, ctx: &egui::Context, done: Done) {
        match done {
            Done::Hits { asked, result } => {
                self.asking = None;
                self.answered = Some(asked);
                let (hits, truncated, error) = match result {
                    Ok((hits, truncated)) => (hits, truncated, None),
                    Err(err) => (Vec::new(), false, Some(err)),
                };
                self.hits = hits;
                self.truncated = truncated;
                self.search_error = error;
            }
            Done::Where { key, path, clips } => {
                if let Some(page) = self.pages.get_mut(&key) {
                    page.path = Some(path);
                    page.clips = clips;
                }
            }
            Done::Detail { key, result } => {
                if let Some(page) = self.pages.get_mut(&key) {
                    page.loading = false;
                    match result {
                        Ok((detail, links)) => {
                            page.detail = detail;
                            page.links = links;
                        }
                        Err(err) => page.error = Some(err),
                    }
                }
            }
            Done::Art { key, result } => {
                let state = match result {
                    Ok(picture) => ArtState::Ready(upload(ctx, &key, picture)),
                    Err(err) => ArtState::Missing(err),
                };
                if let Some(slot) = self.art.get_mut(&key) {
                    slot.state = state;
                }
            }
            Done::Raw { spot, raw } => {
                if self.raw.as_ref().is_some_and(|(at, _)| *at == spot) {
                    self.raw = Some((spot, raw));
                }
            }
            Done::Named { key, subject } => {
                self.named.insert(key, subject);
            }
            Done::Saved { out, result } => {
                self.saved = Some((out, result));
            }
            Done::Located(seek, _) if seek != self.seek => {}
            Done::Located(_, result) => {
                self.locating = false;
                self.located = Some(result);
            }
        }
    }

    /// 지금 찾는 중인지.
    pub fn searching(&self) -> bool {
        self.asking.is_some()
    }

    /// 찾을 것이 있는지(찾는 말이 있거나 종류를 골랐는지).
    pub fn wants_hits(&self) -> bool {
        !self.query.trim().is_empty() || self.kind.is_some()
    }

    /// [`Self::hits`] 가 지금 찾는 말의 결과인지.
    pub fn is_answered(&self) -> bool {
        let asked = (self.query.trim().to_lowercase(), self.kind);
        self.answered.as_ref() == Some(&asked)
    }

    /// 글자를 칠 때마다 찾되 한 번에 하나만 돌린다. 찾는 동안 바뀐 말은 끝난 뒤에 찾는다.
    fn search(&mut self) {
        let asked = (self.query.trim().to_lowercase(), self.kind);
        if self.asking.is_some() || self.answered.as_ref() == Some(&asked) {
            return;
        }
        if !self.wants_hits() {
            self.hits.clear();
            self.answered = None;
            self.search_error = None;
            return;
        }
        let Some(root) = self.root.clone() else {
            return;
        };
        self.asking = Some(asked.clone());
        self.spawn(move |ops| Done::Hits {
            result: lookup(ops, &root, &asked),
            asked,
        });
    }

    /// 이름표에서 번호로 찾은 대상. 처음 부를 때 찾기 시작한다.
    pub fn named(&mut self, kind: &'static str, id: i32) -> Option<&Subject> {
        let key = (kind, id);
        let asked = self.named.contains_key(&key);
        if !asked {
            self.named.insert(key, None);
            if let Some(root) = self.root.clone() {
                self.spawn(move |ops| Done::Named {
                    key,
                    subject: by_id(ops, &root, kind, id),
                });
            }
        }
        self.named.get(&key)?.as_ref()
    }

    /// 대상의 설명. 처음 부를 때 읽기 시작한다.
    pub fn page(&mut self, subject: &Subject) -> &Page {
        let key = subject.key();
        // 같은 번호라도 다른 자리의 것을 읽어 두었거나 자리를 찾지 못했으면 다시 읽는다.
        let elsewhere =
            |page: &Page| !page.loading && subject.at.is_some() && page.path != subject.at;
        if self.pages.get(&key).is_some_and(elsewhere) {
            self.pages.remove(&key);
        }
        if !self.pages.contains_key(&key) {
            let loading = self.root.is_some();
            let page = Page {
                loading,
                ..Page::default()
            };
            self.pages.insert(key, page);
            if let Some(root) = self.root.clone() {
                self.read_page(root, subject.clone());
            }
        }
        &self.pages[&key]
    }

    fn read_page(&self, root: PathBuf, subject: Subject) {
        let publish = self.publisher();
        let key = subject.key();
        self.spawn(move |ops| {
            let path = match resolve(ops, &root, &subject) {
                Ok(path) => path,
                Err(err) => {
                    return Done::Detail {
                        key,
                        result: Err(err),
                    }
                }
            };
            publish(Done::Where {
                key,
                clips: clips(ops, &root, subject.kind, &path),
                path: path.clone(),
            });
            let reader = Reader {
                ops,
                root: &root,
                path: &path,
                id: subject.id,
            };
            let result = (subject.kind.detail)(&reader).map(|detail| {
                let links = name_links(ops, &root, &detail);
                (detail, links)
            });
            Done::Detail { key, result }
        });
    }

    /// 대상의 그림 한 장.
    pub fn still(&mut self, subject: &Subject) -> &ArtState {
        let wanted = subject.clone();
        self.paint(
            ArtKey::Still(subject.key(), subject.at.clone()),
            move |ops, root| {
                let path = resolve(ops, root, &wanted)?;
                one(&still_png(ops, root, wanted.kind, &path)?)
            },
        )
    }

    /// 움직이는 그림.
    pub fn clip(&mut self, path: &str) -> &ArtState {
        let at = path.to_owned();
        self.paint(ArtKey::Clip(path.to_owned()), move |ops, root| {
            clip(ops, root, &at)
        })
    }

    /// 게임 안 설명창 그림.
    pub fn window(&mut self, subject: &Subject) -> &ArtState {
        let wanted = subject.clone();
        self.paint(
            ArtKey::Window(subject.key(), subject.at.clone()),
            move |ops, root| {
                let path = resolve(ops, root, &wanted)?;
                one(&window_png(ops, root, wanted.kind, &path)?)
            },
        )
    }

    /// 파일 안 마디 하나. 고른 것이 바뀔 때 읽기 시작한다.
    pub fn raw(&mut self, spot: &Spot) -> &Raw {
        if self.raw.as_ref().is_none_or(|(at, _)| at != spot) {
            let at = spot.clone();
            self.spawn(move |ops| Done::Raw {
                raw: read_raw(ops, &at),
                spot: at,
            });
        }
        let raw = self.raw.take().filter(|(at, _)| at == spot);
        let loading = Raw {
            loading: true,
            ..Raw::default()
        };
        &self.raw.insert(raw.unwrap_or((spot.clone(), loading))).1
    }

    /// 파일 안 마디의 그림 한 장.
    pub fn raw_still(&mut self, spot: &Spot) -> &ArtState {
        let (file, path) = spot.clone();
        self.paint_from(
            Some(file),
            ArtKey::RawStill(spot.clone()),
            move |ops, file| one(&ops.export_png(file, &path).map_err(|err| err.message)?),
        )
    }

    /// 파일 안 마디의 움직이는 그림.
    pub fn raw_clip(&mut self, spot: &Spot) -> &ArtState {
        let (file, path) = spot.clone();
        self.paint_from(
            Some(file),
            ArtKey::RawClip(spot.clone()),
            move |ops, file| clip(ops, file, &path),
        )
    }

    fn paint(
        &mut self,
        key: ArtKey,
        make: impl FnOnce(&AppOps, &Path) -> Result<Picture, String> + Send + 'static,
    ) -> &ArtState {
        self.paint_from(self.root.clone(), key, make)
    }

    fn paint_from(
        &mut self,
        root: Option<PathBuf>,
        key: ArtKey,
        make: impl FnOnce(&AppOps, &Path) -> Result<Picture, String> + Send + 'static,
    ) -> &ArtState {
        if !self.art.contains_key(&key) {
            let state = match root {
                Some(root) => {
                    let publish = self.publisher();
                    let (ops, key) = (self.ops.clone(), key.clone());
                    let (now, live) = (
                        self.generation.load(Ordering::SeqCst),
                        self.generation.clone(),
                    );
                    self.painter(Box::new(move || {
                        if live.load(Ordering::SeqCst) == now {
                            let result = make(&ops, &root);
                            publish(Done::Art { key, result });
                        }
                    }));
                    ArtState::Loading
                }
                None => ArtState::Missing("데이터 폴더가 없어요.".into()),
            };
            self.art.insert(key.clone(), Slot { state, used: 0 });
        }
        let slot = self.art.entry(key).or_insert(Slot {
            state: ArtState::Loading,
            used: 0,
        });
        slot.used = self.tick;
        &slot.state
    }

    /// 오래 안 쓴 그림을 버린다. 이번 프레임이나 바로 앞 프레임에 쓴 것과 푸는 중인 것은 둔다.
    fn forget_old_art(&mut self) {
        for (kept, clip) in [(STILLS_KEPT, false), (CLIPS_KEPT, true)] {
            let mut old: Vec<(u64, ArtKey)> = self
                .art
                .iter()
                .filter(|(key, slot)| {
                    matches!(key, ArtKey::Clip(_) | ArtKey::RawClip(_)) == clip
                        && !matches!(slot.state, ArtState::Loading)
                })
                .map(|(key, slot)| (slot.used, key.clone()))
                .collect();
            if old.len() <= kept {
                continue;
            }
            old.sort_unstable_by_key(|(used, _)| *used);
            let extra = old.len() - kept;
            for (used, key) in old.into_iter().take(extra) {
                if used + 1 < self.tick {
                    self.art.remove(&key);
                }
            }
        }
    }

    /// 묻던 원본 자리를 잊는다.
    pub fn stop_locating(&mut self) {
        self.seek += 1;
        self.locating = false;
        self.located = None;
    }

    /// 대상의 원본 마디가 든 파일을 찾는다. 결과는 [`Self::located`] 로 온다.
    pub fn locate(&mut self, subject: &Subject) {
        let Some(root) = self.root.clone() else {
            return;
        };
        self.locating = true;
        self.seek += 1;
        let seek = self.seek;
        let subject = subject.clone();
        self.spawn(move |ops| Done::Located(seek, locate(ops, &root, &subject)));
    }

    /// 뒤 스레드에서 `make` 로 만든 내용을 `out` 에 쓴다. 결과는 [`Self::saved`] 로 온다. `file` 을
    /// 주면 데이터 폴더가 아니라 그 파일에서 읽는다.
    pub fn save(
        &mut self,
        file: Option<PathBuf>,
        out: PathBuf,
        make: impl FnOnce(&AppOps, &Path) -> Result<Vec<u8>, String> + Send + 'static,
    ) {
        let Some(root) = file.or_else(|| self.root.clone()) else {
            return;
        };
        self.spawn(move |ops| Done::Saved {
            result: make(ops, &root)
                .and_then(|bytes| std::fs::write(&out, bytes).map_err(|err| err.to_string())),
            out,
        });
    }

    fn publisher(&self) -> impl Fn(Done) + Send + 'static {
        let tx = self.tx.clone();
        let waker = self.waker.clone();
        let generation = self.generation.load(Ordering::SeqCst);
        move |done| {
            let _ = tx.send((generation, done));
            if let Some(ctx) = &waker {
                ctx.request_repaint();
            }
        }
    }

    fn spawn(&self, work: impl FnOnce(&AppOps) -> Done + Send + 'static) {
        let publish = self.publisher();
        let ops = self.ops.clone();
        std::thread::spawn(move || publish(work(&ops)));
    }

    fn painter(&mut self, job: Job) {
        let jobs = self.painters.get_or_insert_with(|| {
            let (tx, rx) = crossbeam_channel::unbounded::<Job>();
            for _ in 0..PAINTERS {
                let rx = rx.clone();
                std::thread::spawn(move || rx.iter().for_each(|job| job()));
            }
            tx
        });
        let _ = jobs.send(job);
    }
}

fn upload(ctx: &egui::Context, key: &ArtKey, picture: Picture) -> Art {
    let size = egui::vec2(picture.size[0] as f32, picture.size[1] as f32);
    let frames = picture
        .frames
        .iter()
        .enumerate()
        .map(|(i, (rgba, ms))| {
            let image = egui::ColorImage::from_rgba_unmultiplied(picture.size, rgba);
            let name = format!("{key:?}/{i}");
            (
                ctx.load_texture(name, image, egui::TextureOptions::NEAREST),
                *ms,
            )
        })
        .collect();
    Art {
        frames,
        size,
        cut: picture.cut,
    }
}

/// `string.lookup` 을 종류마다 불러 모은다. 이름이 똑같은 것, 그 말로 시작하는 것 순서로 놓는다.
fn lookup(
    ops: &AppOps,
    root: &Path,
    (query, only): &Asked,
) -> Result<(Vec<Subject>, bool), String> {
    let mut hits: Vec<Subject> = Vec::new();
    let mut truncated = false;
    let id = query.parse::<i32>().ok();
    for kind in KINDS.iter().filter(|k| only.is_none_or(|id| id == k.id)) {
        let base = json!({ "root": root.to_string_lossy(), "kind": kind.id });
        let mut asks = Vec::new();
        if let Some(id) = id {
            let mut input = base.clone();
            input["id"] = Value::from(id);
            asks.push(input);
        }
        let mut input = base;
        input["limit"] = Value::from(HITS_PER_KIND);
        if !query.is_empty() {
            input["name_contains"] = Value::from(query.as_str());
        }
        asks.push(input);
        for input in asks {
            let out = ops
                .call("string.lookup", &input)
                .map_err(|err| err.message)?;
            truncated |= out["truncated"].as_bool() == Some(true);
            for m in out["matches"].as_array().into_iter().flatten() {
                let Some(subject) = Subject::from_match(m) else {
                    continue;
                };
                if Some(subject.id) != id || !hits.contains(&subject) {
                    hits.push(subject);
                }
            }
        }
    }
    // 정렬은 순서를 지키므로 같은 등급 안에서는 종류 표의 순서와 ID 순서가 남는다.
    hits.sort_by_key(|s| {
        let name = s.name.to_lowercase();
        if Some(s.id) == id || name == *query {
            0
        } else if name.starts_with(query.as_str()) {
            1
        } else {
            2
        }
    });
    Ok((hits, truncated))
}

/// 대상 마디의 가상 경로. 후보를 차례로 열어 본다.
fn resolve(ops: &AppOps, root: &Path, subject: &Subject) -> Result<String, String> {
    if let Some(at) = &subject.at {
        return Ok(at.clone());
    }
    let exists = |path: &str| {
        let input = json!({ "root": root.to_string_lossy(), "path": path, "depth": 0 });
        ops.call("node.get", &input).is_ok()
    };
    for segs in candidates(subject) {
        let Some(any) = segs.iter().position(String::is_empty) else {
            let path = segs.join("/");
            if exists(&path) {
                return Ok(path);
            }
            continue;
        };
        // 빈 조각은 "아무 폴더"다.
        let parent = segs[..any].join("/");
        let input = json!({ "root": root.to_string_lossy(), "path": parent, "limit": 1000 });
        let Ok(list) = ops.call("node.list", &input) else {
            continue;
        };
        for child in list["children"].as_array().into_iter().flatten() {
            if child["kind"] != "directory" {
                continue;
            }
            let Some(name) = child["name"].as_str() else {
                continue;
            };
            let path = format!("{parent}/{name}/{}", segs[any + 1..].join("/"));
            if exists(&path) {
                return Ok(path);
            }
        }
    }
    Err("이름표에는 있지만 데이터에서 찾지 못했어요.".into())
}

fn candidates(subject: &Subject) -> Vec<Vec<String>> {
    if let Some(at) = &subject.at {
        return vec![at.split('/').map(str::to_owned).collect()];
    }
    wz_db::tree_nav::object_paths_for_string(&subject.id.to_string(), &subject.full_path)
}

/// 대상 마디의 내용. 다른 대상의 그림을 빌려 쓰면(`info/link`) 그 경로도 돌려준다.
fn contents(ops: &AppOps, root: &Path, path: &str) -> Option<(Value, Option<String>)> {
    let input =
        json!({ "root": root.to_string_lossy(), "path": path, "depth": 3, "max_nodes": 5000 });
    let node = ops.call("node.get", &input).ok()?["node"].take();
    let info = child(&node, "info").and_then(|info| child(info, "link"));
    let link = info.and_then(|link| match &link["value"] {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    });
    // `Mob/8800000.img` → `Mob/<link>.img`. 번호는 원본 이름처럼 0 을 채운다.
    let linked = link.and_then(|id| {
        let (dir, name) = path.rsplit_once('/')?;
        let width = name.strip_suffix(".img")?.len();
        Some(format!("{dir}/{id:0>width$}.img"))
    });
    Some((node, linked.filter(|linked| linked != path)))
}

fn child<'a>(node: &'a Value, name: &str) -> Option<&'a Value> {
    let children = node["children"].as_array()?;
    children.iter().find(|c| c["name"] == name)
}

/// 작업대가 한 번에 보이는 자식 수.
const RAW_ROWS: usize = 500;

fn read_raw(ops: &AppOps, (file, path): &Spot) -> Raw {
    let path = path.trim_start_matches('/');
    let input =
        json!({ "root": file.to_string_lossy(), "path": path, "depth": 3, "max_nodes": 5000 });
    let node = match ops.call("node.get", &input) {
        Ok(mut out) => out["node"].take(),
        Err(err) => {
            return Raw {
                error: Some(err.message),
                ..Raw::default()
            }
        }
    };
    let under = |name: &str| format!("{path}/{name}").trim_end_matches('/').to_owned();
    let children = node["children"].as_array().map_or(&[][..], Vec::as_slice);
    let count = node["child_count"].as_u64().unwrap_or(0) as usize;
    let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
    let names = match is_canvas(child(&node, "0")) {
        true => vec![String::new()],
        false => clip_names(&node),
    };
    let still = is_canvas(Some(&node))
        .then(String::new)
        .or_else(|| canvas_name(&node));
    Raw {
        value: node.get("value").map(|_| raw_value(&node)),
        rows: children
            .iter()
            .take(RAW_ROWS)
            .map(|c| (text(&c["name"]), raw_value(c)))
            .collect(),
        more: count.saturating_sub(children.len().min(RAW_ROWS)),
        clips: names
            .into_iter()
            .map(|name| (name.clone(), under(&name)))
            .collect(),
        still: still.map(|name| under(&name)),
        loading: false,
        error: None,
    }
}

/// 마디의 값을 읽을 수 있는 한 줄로.
fn raw_value(node: &Value) -> String {
    let (value, inside) = (&node["value"], node["child_count"].as_u64().unwrap_or(0));
    let number = |key: &str| value[key].as_i64().unwrap_or(0);
    match node["value_type"].as_str() {
        Some("Canvas") => format!("그림 {}×{}", number("width"), number("height")),
        Some("Vector") => format!("{}, {}", number("x"), number("y")),
        Some("Sound") => "소리".to_owned(),
        Some("Property") | None if inside > 0 => format!("안에 {inside}개"),
        // 이미지와 폴더는 열어 보기 전에는 수를 모른다.
        None => String::new(),
        Some(kind) => match value {
            Value::String(text) if kind == "UOL" => format!("→ {text}"),
            Value::String(text) => text.clone(),
            Value::Null => String::new(),
            other => other.to_string(),
        },
    }
}

fn is_canvas(node: Option<&Value>) -> bool {
    node.is_some_and(|node| node["value_type"] == "Canvas")
}

/// 처음 나오는 그림 마디의 이름(`info/icon`).
fn canvas_name(node: &Value) -> Option<String> {
    let children = node["children"].as_array()?;
    children.iter().find_map(|c| {
        let name = c["name"].as_str()?;
        if is_canvas(Some(c)) {
            return Some(name.to_owned());
        }
        canvas_name(c).map(|inner| format!("{name}/{inner}"))
    })
}

/// 첫 프레임(`0`)이 그림인 마디의 이름(`stand`, `hit/0`).
fn clip_names(node: &Value) -> Vec<String> {
    fn walk(node: &Value, name: &str, out: &mut Vec<String>) {
        if is_canvas(child(node, "0")) && !name.is_empty() {
            out.push(name.to_owned());
            return;
        }
        for c in node["children"].as_array().into_iter().flatten() {
            let Some(part) = c["name"].as_str() else {
                continue;
            };
            if name.is_empty() && part == "info" {
                continue;
            }
            let inner = if name.is_empty() {
                part.to_owned()
            } else {
                format!("{name}/{part}")
            };
            walk(c, &inner, out);
        }
    }
    let mut out = Vec::new();
    walk(node, "", &mut out);
    out
}

/// 대상에서 움직이는 그림이 있는 마디. 세 단계까지 찾는다.
fn clips(ops: &AppOps, root: &Path, kind: &Kind, path: &str) -> Vec<(String, String)> {
    if !kind.moves {
        return Vec::new();
    }
    let mut at = path.to_owned();
    for _ in 0..4 {
        let Some((node, linked)) = contents(ops, root, &at) else {
            break;
        };
        let names = clip_names(&node);
        if !names.is_empty() {
            return names
                .into_iter()
                .map(|name| {
                    let path = format!("{at}/{name}");
                    (name, path)
                })
                .collect();
        }
        match linked {
            Some(next) => at = next,
            None => break,
        }
    }
    Vec::new()
}

/// 이어진 것의 이름을 찾는다. 이름표에 없는 것은 번호로 보인다.
fn name_links(ops: &AppOps, root: &Path, detail: &Detail) -> Vec<Links> {
    let mut out = Vec::new();
    for group in &detail.groups {
        let Some(kind) = kinds::find(group.kind) else {
            continue;
        };
        let subjects = group
            .ids
            .iter()
            .take(LINKS_SHOWN)
            .map(|&id| by_id(ops, root, kind.id, id).unwrap_or_else(|| nameless(kind, id)));
        out.push(Links {
            title: group.title,
            subjects: subjects.collect(),
            more: group.ids.len().saturating_sub(LINKS_SHOWN),
        });
    }
    out
}

/// 이름표에서 번호로 찾은 대상.
pub fn by_id(ops: &AppOps, root: &Path, kind: &str, id: i32) -> Option<Subject> {
    let input = json!({ "root": root.to_string_lossy(), "kind": kind, "id": id });
    let out = ops.call("string.lookup", &input).ok()?;
    Subject::from_match(&out["matches"][0])
}

/// 이름표에 없는 대상. 자리는 이름표가 있을 때와 같은 규칙으로 정한다.
pub fn nameless(kind: &'static Kind, id: i32) -> Subject {
    let table = match kind.id {
        "map" => "Map.img",
        "mob" => "Mob.img",
        "npc" => "Npc.img",
        "skill" => "Skill.img",
        _ => "",
    };
    Subject {
        kind,
        id,
        name: format!("{} {id}", kind.name),
        street: None,
        desc: None,
        full_path: table.to_owned(),
        at: None,
    }
}

/// 게임 안 설명창 PNG.
pub fn window_png(ops: &AppOps, root: &Path, kind: &Kind, path: &str) -> Result<Vec<u8>, String> {
    let make = kind.window.ok_or("이 종류는 설명창이 없어요.")?;
    let window = make(&root.to_string_lossy(), path);
    ops.call_with(window.op, &window.input, |out| {
        match out
            .pointer("/items/0/error/message")
            .and_then(Value::as_str)
        {
            Some(why) => Err(wz_app::AppError::not_found(why)),
            None => wz_app::read_artifact(out.pointer(window.png).unwrap_or(&Value::Null)),
        }
    })
    .map_err(|err| err.message)
}

/// 대상의 그림 한 장(PNG). 제 그림이 없으면 `info/link` 를 따라간다.
pub fn still_png(ops: &AppOps, root: &Path, kind: &Kind, path: &str) -> Result<Vec<u8>, String> {
    let mut at = path.to_owned();
    for _ in 0..4 {
        for sub in kind.still {
            let full = if sub.is_empty() {
                at.clone()
            } else {
                format!("{at}/{sub}")
            };
            if let Ok(png) = ops.export_png(root, &full) {
                return Ok(png);
            }
        }
        match contents(ops, root, &at) {
            Some((_, Some(next))) => at = next,
            _ => break,
        }
    }
    Err("그림이 없어요.".into())
}

fn one(png: &[u8]) -> Result<Picture, String> {
    let (w, h, rgba) = wz_image::decode_png_rgba8(png)?;
    Ok(Picture {
        size: [w as usize, h as usize],
        frames: vec![(rgba, 0)],
        cut: false,
    })
}

fn clip(ops: &AppOps, root: &Path, path: &str) -> Result<Picture, String> {
    // `clip` 을 주면 프레임마다 origin 을 맞춘 같은 크기의 그림이 온다.
    let input = json!({
        "root": root.to_string_lossy(), "path": path, "format": "frames", "clip": {},
        "max_pixels": CLIP_PIXELS,
    });
    ops.call_with("canvas.export_anim", &input, |out| {
        let number = |v: &Value| v.as_u64().and_then(|n| usize::try_from(n).ok());
        let size = [
            number(&out["width"]).unwrap_or(0),
            number(&out["height"]).unwrap_or(0),
        ];
        let images = out["images"].as_array().map_or(&[][..], Vec::as_slice);
        let mut frames = Vec::new();
        for (i, image) in images.iter().enumerate() {
            let png = wz_app::read_artifact(image)?;
            let (w, h, rgba) =
                wz_image::decode_png_rgba8(&png).map_err(wz_app::AppError::internal)?;
            if [w as usize, h as usize] == size {
                let ms = out["delays_ms"][i].as_u64().unwrap_or(100);
                frames.push((rgba, u32::try_from(ms).unwrap_or(100)));
            }
        }
        if frames.is_empty() {
            return Err(wz_app::AppError::not_found("움직이는 그림이 없어요."));
        }
        Ok(Picture {
            size,
            cut: out["truncated"] == true,
            frames,
        })
    })
    .map_err(|err| err.message)
}

/// 대상 마디가 든 파일과 그 안 트리 경로(`/0100100.img`).
fn locate(ops: &AppOps, root: &Path, subject: &Subject) -> Result<Located, String> {
    let path = resolve(ops, root, subject)?;
    place(root, &path).ok_or_else(|| "이 항목이 든 원본 파일을 찾지 못했어요.".into())
}

/// 가상 경로 `path` 가 든 파일과 그 안 트리 경로. 여러 파일에 있으면 앱이 여는 것을 고른다
/// (wz-app `dir_child`): `Packs` 의 뒤 팩부터, 그다음 얕은 폴더의 것부터.
fn place(root: &Path, path: &str) -> Option<Located> {
    let segs: Vec<String> = path.split('/').map(str::to_owned).collect();
    let image = segs.iter().position(|s| s.ends_with(".img"))?;
    let packs = wz_core::packs::files(root).unwrap_or_default();
    let trees = wz_core::packs::read_trees(&packs, &|| false).unwrap_or_default();
    for (file, tree) in packs.into_iter().zip(trees).rev() {
        let holds = tree.is_ok_and(|tree| {
            let blocks = crate::async_io::dir_block_map(&tree);
            crate::async_io::resolve_object_path(&tree, &blocks, &segs[..=image]).is_some()
        });
        if holds {
            if let Some(path) = path_in(&file, &segs) {
                return Some((file, path));
            }
        }
    }
    let mut dir = root.to_path_buf();
    for (i, name) in segs[..image].iter().enumerate() {
        let rest = &segs[i + 1..];
        let mut files = vec![dir.join(format!("{name}.wz"))];
        dir.push(name);
        if i + 1 == image {
            files.push(dir.join(&segs[image]));
        }
        files.extend(own_archives(&dir, name).into_iter().rev());
        for file in files.into_iter().filter(|file| file.is_file()) {
            if let Some(path) = path_in(&file, rest) {
                return Some((file, path));
            }
        }
    }
    None
}

/// `dir` 이 이름표(`String`)가 든 데이터 폴더인지. 이름표가 `Packs` 에만 있을 수도 있다.
pub fn is_data_root(dir: &Path) -> bool {
    if dir.join("String").is_dir() || dir.join("String.wz").is_file() {
        return true;
    }
    let packs = wz_core::packs::files(dir).unwrap_or_default();
    let trees = wz_core::packs::read_trees(&packs, &|| false).unwrap_or_default();
    let mut entries = trees.iter().flatten().flat_map(|tree| &tree.root.entries);
    entries.any(|entry| entry.name.as_deref() == Some("String"))
}

/// 폴더 `dir` 의 내용을 나눠 담은 파일(`Mob/Mob.wz`, `Mob/Mob_000.wz` …)을 이름순으로.
fn own_archives(dir: &Path, name: &str) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let own = |file: &PathBuf| {
        let file = file.file_name().and_then(|n| n.to_str());
        file.and_then(|n| n.strip_suffix(".wz"))
            .is_some_and(|stem| is_own(stem, name))
    };
    let mut out: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(own).collect();
    out.sort();
    out
}

/// 폴더 `own` 의 내용을 나눠 담은 파일(`own.wz`, `own_000.wz` …)의 이름인지.
pub fn is_own(stem: &str, own: &str) -> bool {
    let number = stem.strip_prefix(own).map(|rest| rest.strip_prefix('_'));
    let digits = |n: &str| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit());
    stem == own || number.flatten().is_some_and(digits)
}

fn path_in(file: &Path, segs: &[String]) -> Option<String> {
    let archive = Arc::new(wz_core::WzArchive::open(file).ok()?);
    let tree = archive.read_tree().ok()?;
    let blocks = crate::async_io::dir_block_map(&tree);
    let path = crate::async_io::resolve_object_path(&tree, &blocks, segs).or_else(|| {
        // 팩의 엔트리 이름은 루트부터의 전체 경로다(`Mob/0100100.img`).
        let image = segs.iter().position(|s| s.ends_with(".img"))?;
        crate::async_io::resolve_object_path(
            &tree,
            &blocks,
            &[&[segs[..=image].join("/")], &segs[image + 1..]].concat(),
        )
    })?;
    // 이미지만 있고 그 안에 대상이 없으면 다른 후보를 본다(`0300.img` 와 `03001.img`).
    let files = crate::state::FileTree {
        tree: &tree,
        dir_blocks: &blocks,
        archive: &archive,
    };
    crate::async_io::inner_path_exists(&files, &path).then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn demo() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("Data");
        corpus_builder::demo::write_data_root(&root, corpus_builder::demo::Edition::New).unwrap();
        (dir, root)
    }

    /// 이미지가 있어도 그 안에 대상이 없으면 찾은 것이 아니다.
    #[test]
    fn a_place_is_found_only_with_its_inner_node() {
        let (_dir, root) = demo();
        let file = root.join("Skill/Skill_000.wz");
        let find = |segs: [&str; 3]| path_in(&file, &segs.map(str::to_owned));
        assert!(find(["100.img", "skill", "1001005"]).is_some());
        assert_eq!(find(["100.img", "skill", "1009999"]), None);
    }

    /// 같은 이미지가 여러 파일에 있으면 상세에서 본 것이 든 파일을 연다.
    #[test]
    fn the_place_is_the_file_that_is_shown() {
        use corpus_builder::{ms_v2_pack, pkg1_with_images, WzBuilder};
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("Mob")).unwrap();
        std::fs::create_dir_all(root.join("Packs")).unwrap();
        let name = "0100100.img";
        let body = |level| {
            let mut b = WzBuilder::new();
            let marker = b.root_property_begin();
            b.value_int("level", level);
            b.root_property_end(marker, 1);
            b.into_vec()
        };
        let wz = |level| pkg1_with_images(&[(name, &body(level))]);
        let pack = |file, level| ms_v2_pack(file, &[("Mob/0100100.img", &body(level))]);
        // 뒤에 놓은 것이 앞의 것을 이긴다.
        let steps = [
            ("Mob/Mob_000.wz", wz(1)),
            ("Mob/Mob_001.wz", wz(2)),
            ("Mob/0100100.img", body(3)),
            ("Mob.wz", wz(4)),
            ("Packs/Mob_00000.ms", pack("Mob_00000.ms", 5)),
            ("Packs/Zeta.ms", pack("Zeta.ms", 6)),
        ];
        let path = "Mob/0100100.img";
        for (level, (file, bytes)) in (1..).zip(steps) {
            std::fs::write(root.join(file), bytes).unwrap();
            let ops = AppOps::default();
            let input = json!({
                "root": root.to_string_lossy(), "path": format!("{path}/level"), "depth": 0,
            });
            let shown = ops.call("node.get", &input).unwrap();
            assert_eq!(shown["node"]["value"], json!(level), "{file}: {shown}");
            let (found, _) = place(root, path).expect(file);
            assert_eq!(found, root.join(file));
        }
    }

    #[test]
    fn links_are_marked_in_raw_values() {
        let node = |kind: &str| json!({ "value_type": kind, "value": "../0", "child_count": 0 });
        assert_eq!(raw_value(&node("UOL")), "→ ../0");
        assert_eq!(raw_value(&node("Str")), "../0");
        let uol = wz_core::image::ImageValue::Uol("../0".into());
        assert_eq!(uol.type_name(), "UOL");
    }

    /// 파일에 적힌 지연이 아주 커도 몇 번째 프레임인지 셀 수 있다.
    #[test]
    fn huge_delays_do_not_overflow() {
        let ctx = egui::Context::default();
        let frame = || {
            let image = egui::ColorImage::filled([1, 1], egui::Color32::WHITE);
            ctx.load_texture("frame", image, egui::TextureOptions::NEAREST)
        };
        let art = Art {
            frames: vec![(frame(), 1 << 31), (frame(), 1 << 31)],
            size: egui::Vec2::splat(1.0),
            cut: false,
        };
        let (shown, _) = art.frame_at(f64::from(1u32 << 31) / 1000.0 + 1.0).unwrap();
        assert_eq!(shown.id(), art.frames[1].0.id());
    }

    /// 이름표가 팩에만 있는 폴더도 데이터 폴더다.
    #[test]
    fn names_in_a_pack_make_a_data_root() {
        let dir = tempfile::tempdir().unwrap();
        let packs = dir.path().join("Packs");
        std::fs::create_dir_all(&packs).unwrap();
        let write = |file: &str, entry: &str| {
            let pack = corpus_builder::ms_v2_pack(file, &[(entry, &[0; 4])]);
            std::fs::write(packs.join(file), pack).unwrap();
        };
        write("Mob_00000.ms", "Mob/0100100.img");
        assert!(!is_data_root(dir.path()));
        write("String_00000.ms", "String/Mob.img");
        assert!(is_data_root(dir.path()));
    }

    /// 그리지 않고 결과가 올 때까지 기다린다.
    fn until(library: &mut Library, done: impl Fn(&mut Library) -> bool) {
        let ctx = egui::Context::default();
        let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
        loop {
            library.poll(&ctx);
            if done(library) {
                return;
            }
            assert!(std::time::Instant::now() < end, "결과가 오지 않는다");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    fn find(library: &mut Library, query: &str) -> Vec<Subject> {
        library.query = query.to_owned();
        library.kind = None;
        let asked = (query.to_lowercase(), None);
        until(library, |l| l.answered.as_ref() == Some(&asked));
        assert_eq!(library.search_error, None);
        library.hits.clone()
    }

    #[test]
    fn a_mob_is_found_read_and_located() {
        let (_dir, root) = demo();
        let mut library = Library::default();
        library.set_root(&AppOps::default(), Some(root.clone()));
        let hits = find(&mut library, "풀잎 젤리");
        let mob = hits[0].clone();
        assert_eq!(mob.key(), ("mob", 100_100));
        assert_eq!(find(&mut library, "100100")[0], mob, "번호로도 찾는다");

        until(&mut library, |l| !l.page(&mob).loading);
        let page = library.page(&mob);
        assert_eq!(page.error, None);
        assert_eq!(page.path.as_deref(), Some("Mob/0100100.img"));
        assert!(
            page.clips.iter().any(|(name, _)| name == "stand"),
            "{page:?}"
        );
        assert!(page.detail.facts.contains(&("레벨".into(), "3".into())));
        assert_eq!(page.links[0].subjects[0].name, "젤리 들판");

        let clip = page.clips[0].1.clone();
        until(&mut library, |l| {
            !matches!(l.clip(&clip), ArtState::Loading)
        });
        assert!(matches!(library.clip(&clip), ArtState::Ready(a) if a.frames.len() > 1));

        library.locate(&mob);
        until(&mut library, |l| l.located.is_some());
        let file = root.join("Mob").join("Mob_000.wz");
        assert_eq!(library.located, Some(Ok((file, "/0100100.img".into()))));
    }

    /// 종류 표의 모든 종류에서 이름, 설명, 그림 한 장, 원본 자리가 나온다.
    #[test]
    fn every_kind_has_a_page_and_a_picture() {
        let (_dir, root) = demo();
        let mut library = Library::default();
        library.set_root(&AppOps::default(), Some(root));
        for kind in KINDS {
            library.query.clear();
            library.kind = Some(kind.id);
            let asked = (String::new(), Some(kind.id));
            until(&mut library, |l| l.answered.as_ref() == Some(&asked));
            let subject = library.hits.first().cloned().expect(kind.id);
            until(&mut library, |l| !l.page(&subject).loading);
            assert_eq!(library.page(&subject).error, None, "{subject:?}");
            until(&mut library, |l| {
                !matches!(l.still(&subject), ArtState::Loading)
            });
            if let ArtState::Missing(why) = library.still(&subject) {
                panic!("{subject:?}: {why}");
            }
            library.located = None;
            library.locate(&subject);
            until(&mut library, |l| l.located.is_some());
            assert!(matches!(library.located, Some(Ok(_))), "{subject:?}");
        }
    }

    #[test]
    fn a_new_folder_forgets_the_old_one() {
        let (_dir, root) = demo();
        let mut library = Library::default();
        library.set_root(&AppOps::default(), Some(root));
        let mob = find(&mut library, "풀잎")[0].clone();
        library.page(&mob);
        library.still(&mob);
        library.set_root(&AppOps::default(), None);
        assert!(library.hits.is_empty() && library.pages.is_empty() && library.art.is_empty());
        // 앞 폴더에서 늦게 온 결과는 버린다.
        std::thread::sleep(std::time::Duration::from_millis(300));
        library.poll(&egui::Context::default());
        assert!(library.pages.is_empty() && library.art.is_empty());
    }
}
