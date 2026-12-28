//! Mediacentrum: venster, toetsen en de proefstand die zonder venster plaatjes maakt.
#![allow(dead_code)]
#![cfg_attr(windows, windows_subsystem = "windows")]
mod app;
mod audio;
mod av;
mod bieb;
mod film;
mod forms;
mod gfx;
mod guide;
mod icons;
mod images;
mod iptv;
mod jotta;
mod lijst;
mod net;
mod now;
mod opname;
mod pages;
mod panel;
mod radio;
mod slides;
mod speler;
mod licht;
mod logboek;
mod spotbieb;
mod spotify;
mod start;
mod store;
mod update;
mod text;
mod ui;

use app::{App, Want};
use gfx::{Canvas, Gfx};
use std::sync::Arc;
use std::time::{Duration, Instant};
use ui::Key;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key as K, ModifiersState, NamedKey as N};
use winit::window::{Fullscreen, Window, WindowId};

struct Win {
    win: Arc<Window>,
    surface: wgpu::Surface<'static>,
    cfg: wgpu::SurfaceConfiguration,
    g: Gfx,
}
struct Main {
    w: Option<Win>,
    c: Canvas,
    app: App,
    last: Instant,
    mods: ModifiersState,
    focus: bool,
    hidden: bool,
    wheel: f32,
}

impl Main {
    fn paint(&mut self) {
        let Some(w) = &mut self.w else { return };
        let dt = self.last.elapsed().as_secs_f32().min(0.1);
        self.last = Instant::now();
        self.app.update(&mut w.g, dt);
        if self.hidden {
            return;
        }
        use wgpu::CurrentSurfaceTexture as T;
        let t = match w.surface.get_current_texture() {
            T::Success(t) | T::Suboptimal(t) => t,
            _ => {
                w.surface.configure(&w.g.device, &w.cfg);
                return;
            }
        };
        self.c.begin(w.cfg.width, w.cfg.height, self.app.x.time);
        self.app.draw(&mut self.c);
        w.g.render(&mut self.c, &t.texture.create_view(&Default::default()));
        w.win.pre_present_notify();
        w.g.queue.present(t);
    }
    fn wants(&mut self, el: &ActiveEventLoop) {
        for q in std::mem::take(&mut self.app.want) {
            let Some(w) = &self.w else { return };
            match q {
                Want::Quit => {
                    opname::stop_all();
                    self.app.x.film = None;
                    self.app.x.speler.stop();
                    el.exit();
                }
                Want::Minimize => w.win.set_minimized(true),
                Want::Fullscreen => {
                    let on = w.win.fullscreen().is_none();
                    w.win.set_fullscreen(on.then_some(Fullscreen::Borderless(None)));
                    self.app.x.fullscreen = on;
                }
            }
        }
    }
    fn press(&mut self, k: K, text: Option<&str>) {
        let cmd = self.mods.super_key() || self.mods.control_key();
        let typing = self.app.typing();
        if cmd {
            if let K::Character(s) = &k {
                match s.to_lowercase().as_str() {
                    "v" if typing => {
                        let t = arboard::Clipboard::new().and_then(|mut c| c.get_text()).unwrap_or_default();
                        t.trim().chars().filter(|c| !c.is_control()).for_each(|c| self.app.key(Key::Char(c)));
                    }
                    "p" => self.app.key(Key::Play),
                    "f" => self.app.want.push(Want::Fullscreen),
                    "q" | "w" => self.app.want.push(Want::Quit),
                    "m" => self.app.want.push(Want::Minimize),
                    _ => {}
                }
            }
            return;
        }
        let key = match k {
            K::Named(n) => match n {
                N::ArrowUp => Key::Up,
                N::ArrowDown => Key::Down,
                N::ArrowLeft => Key::Left,
                N::ArrowRight => Key::Right,
                N::Enter => Key::Enter,
                N::Escape | N::BrowserBack => Key::Back,
                N::Backspace if typing => Key::Erase,
                N::Backspace => Key::Back,
                N::Home => Key::Home,
                N::PageUp => Key::PageUp,
                N::PageDown => Key::PageDown,
                N::Tab => Key::Tab,
                N::Space if typing => Key::Char(' '),
                N::Space | N::MediaPlayPause => Key::Play,
                N::MediaStop => Key::Stop,
                N::MediaTrackNext => Key::Next,
                N::MediaTrackPrevious => Key::Prev,
                N::F8 => return self.app.mute(),
                N::F9 | N::F10 => return self.app.volume(self.app.x.audio.volume() + if n == N::F10 { 0.05 } else { -0.05 }),
                N::F11 => return self.app.want.push(Want::Fullscreen),
                _ => return,
            },
            _ => {
                for c in text.unwrap_or("").chars().filter(|c| !c.is_control()) {
                    self.app.key(Key::Char(c));
                }
                return;
            }
        };
        self.app.key(key);
    }
}

impl ApplicationHandler for Main {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.w.is_some() {
            return;
        }
        let mut a = Window::default_attributes().with_title("Mediacentrum").with_inner_size(LogicalSize::new(1280.0, 720.0)).with_min_inner_size(LogicalSize::new(800.0, 450.0));
        if store::flag("volledig", false) {
            a = a.with_fullscreen(Some(Fullscreen::Borderless(None)));
            self.app.x.fullscreen = true;
        }
        #[cfg(target_os = "macos")]
        {
            use winit::platform::macos::WindowAttributesExtMacOS;
            a = a.with_titlebar_transparent(true).with_title_hidden(true).with_titlebar_buttons_hidden(true).with_fullsize_content_view(true);
        }
        #[cfg(not(target_os = "macos"))]
        {
            a = a.with_decorations(false);
        }
        let win = Arc::new(el.create_window(a).expect("venster"));
        let inst = Gfx::instance();
        let surface = inst.create_surface(win.clone()).expect("beeld");
        let g = Gfx::new(&inst, Some(&surface));
        let s = win.inner_size();
        let mut cfg = surface.get_default_config(&g.adapter, s.width.max(1), s.height.max(1)).expect("beeldinstelling");
        cfg.format = g.format;
        cfg.view_formats = vec![];
        cfg.present_mode = wgpu::PresentMode::AutoVsync;
        surface.configure(&g.device, &cfg);
        win.request_redraw();
        self.w = Some(Win { win, surface, cfg, g });
    }
    fn new_events(&mut self, _: &ActiveEventLoop, c: StartCause) {
        if let (StartCause::ResumeTimeReached { .. }, Some(w)) = (c, &self.w) {
            if self.hidden { self.paint() } else { w.win.request_redraw() }
        }
    }
    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, e: WindowEvent) {
        let Some(w) = &mut self.w else { return };
        match e {
            WindowEvent::RedrawRequested => {
                self.paint();
                self.wants(el);
                return;
            }
            WindowEvent::CloseRequested => self.app.want.push(Want::Quit),
            WindowEvent::Resized(s) => {
                w.cfg.width = s.width.max(1);
                w.cfg.height = s.height.max(1);
                w.surface.configure(&w.g.device, &w.cfg);
                self.app.x.fullscreen = w.win.fullscreen().is_some();
            }
            WindowEvent::Focused(f) => self.focus = f,
            WindowEvent::Occluded(o) => self.hidden = o,
            WindowEvent::ModifiersChanged(m) => self.mods = m.state(),
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => self.press(event.logical_key.clone(), event.text.as_deref()),
            WindowEvent::CursorMoved { position, .. } => {
                let k = 720.0 / w.cfg.height as f32;
                self.app.mouse(position.x as f32 * k, position.y as f32 * k);
                w.win.set_cursor_visible(true);
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button, .. } => match button {
                MouseButton::Left => {
                    if self.app.click() && self.app.x.mouse.1 < 60.0 {
                        let _ = w.win.drag_window();
                    }
                }
                MouseButton::Right | MouseButton::Back => self.app.key(Key::Back),
                _ => {}
            },
            WindowEvent::MouseWheel { delta, .. } => {
                self.wheel += match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / 40.0,
                };
                let n = self.wheel.trunc();
                self.wheel -= n;
                if n != 0.0 {
                    self.app.wheel(n.signum() as i32);
                }
            }
            WindowEvent::DroppedFile(p) => film::open(&mut self.app.x, &p.to_string_lossy()),
            _ => return,
        }
        self.wants(el);
        if let Some(w) = &self.w {
            w.win.request_redraw();
        }
    }
    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        let Some(w) = &self.w else { return };
        if !self.hidden && (self.app.x.moving || self.app.film_open()) {
            w.win.request_redraw();
            el.set_control_flow(ControlFlow::Wait);
            return;
        }
        // Het licht op de achtergrond beweegt rustig door.
        let ms = if self.hidden { 250 } else if self.focus { 33 } else { 100 };
        el.set_control_flow(ControlFlow::WaitUntil(self.last + Duration::from_millis(ms)));
    }
}

fn load() {
    spotify::early();
    bieb::scan();
    iptv::load(false);
    jotta::load(false);
}

/// `--proef script map`: speelt een script af en bewaart plaatjes. Zonder venster en zonder geluid.
fn proof(script: &str, out: &str) {
    let audio = audio::Audio::start(0.0, true);
    let mut g = Gfx::new(&Gfx::instance(), None);
    let mut c = Canvas::new();
    let mut a = App::new(audio);
    load();
    let (mut w, mut h) = (1280, 720);
    let frame = |a: &mut App, g: &mut Gfx, c: &mut Canvas, w, h, dt| {
        a.update(g, dt);
        c.begin(w, h, a.x.time);
        a.draw(c);
    };
    for l in std::fs::read_to_string(script).expect("script").lines() {
        let (k, v) = l.trim().split_once(' ').unwrap_or((l.trim(), ""));
        let n: Vec<f32> = v.split_whitespace().filter_map(|x| x.parse().ok()).collect();
        match k {
            "maat" => (w, h) = (n[0] as u32, n[1] as u32),
            "wacht" => (0..(n[0] * 60.0) as usize).for_each(|_| frame(&mut a, &mut g, &mut c, w, h, 1.0 / 60.0)),
            // Echte tijd, voor bestanden die op de achtergrond laden.
            "laad" => {
                let t = Instant::now();
                while t.elapsed().as_secs_f32() < n[0] {
                    frame(&mut a, &mut g, &mut c, w, h, 1.0 / 60.0);
                    std::thread::sleep(Duration::from_millis(16));
                }
            }
            "typ" => v.chars().for_each(|c| a.key(Key::Char(c))),
            "muis" => a.mouse(n[0], n[1]),
            "klik" => {
                a.mouse(n[0], n[1]);
                a.click();
            }
            "schot" => {
                frame(&mut a, &mut g, &mut c, w, h, 0.0);
                g.shot(&mut c, w, h, &format!("{out}/{v}.png"));
            }
            "zoek" => update::check(false),
            "zeg" => a.x.say(v),
            "film" => {
                if let Ok(f) = std::env::var("MC_FILM") {
                    film::open(&mut a.x, &f);
                }
            }
            "op" => a.key(Key::Up),
            "neer" => a.key(Key::Down),
            "links" => a.key(Key::Left),
            "rechts" => a.key(Key::Right),
            "ok" => a.key(Key::Enter),
            "terug" => a.key(Key::Back),
            "start" => a.key(Key::Home),
            _ => {}
        }
        if !matches!(k, "wacht" | "laad" | "schot") {
            frame(&mut a, &mut g, &mut c, w, h, 1.0 / 60.0);
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    logboek::start();
    if args.len() == 2 && args[1] == "--proef-spotify" {
        return spotify::probe();
    }
    if args.len() > 2 && args[1] == "--proef-stream" {
        std::process::exit(!av::probe(&args[2..]) as i32);
    }
    if args.len() == 4 && args[1] == "--proef" {
        return proof(&args[2], &args[3]);
    }
    if args.len() == 3 && args[1] == "--icoon" {
        let (mut g, mut c) = (Gfx::new(&Gfx::instance(), None), Canvas::new());
        c.begin(1024, 1024, 3.0);
        c.background(1.0);
        app::orb(&mut c, 360.0, 360.0, 225.0, true);
        return g.shot(&mut c, 1024, 1024, &args[2]);
    }
    let audio = audio::Audio::start(store::num("volume", 0.7) as f32, false);
    spotify::start(audio.clone());
    load();
    if store::flag("bijwerken", true) {
        update::check(false);
    }
    let el = EventLoop::new().expect("venstersysteem");
    let mut m = Main { w: None, c: Canvas::new(), app: App::new(audio), last: Instant::now(), mods: Default::default(), focus: true, hidden: false, wheel: 0.0 };
    el.run_app(&mut m).expect("lus");
}
