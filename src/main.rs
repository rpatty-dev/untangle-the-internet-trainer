#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod inject;
mod mem;
mod patch;

use eframe::egui::{self, Color32, CornerRadius, Margin, RichText, Stroke};
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

const EXE: &str = "UntangleTheInternet.exe";
// Decimal units (1 KB = 1000 B).
const UNITS: [(&str, i64); 6] = [("B", 1), ("KB", 1_000), ("MB", 1_000_000), ("GB", 1_000_000_000), ("TB", 1_000_000_000_000), ("PB", 1_000_000_000_000_000)];
const QUICK: [(&str, i64); 4] = [("+100 MB", 100_000_000), ("+10 GB", 10_000_000_000), ("+1 TB", 1_000_000_000_000), ("+1 PB", 1_000_000_000_000_000)];

const BG: Color32 = Color32::from_rgb(14, 17, 22);
const CARD: Color32 = Color32::from_rgb(22, 27, 34);
const LINE: Color32 = Color32::from_rgb(38, 45, 56);
const MUTED: Color32 = Color32::from_rgb(132, 141, 154);
const ACCENT: Color32 = Color32::from_rgb(64, 196, 140);
const WARN: Color32 = Color32::from_rgb(230, 170, 70);

enum Link { Waiting(Instant), Scanning(Receiver<Result<mem::Hall, String>>), Ready(mem::Hall), Failed(String, Instant) }

struct App { link: Link, amount: String, unit: usize, msg: Option<(String, bool, Instant)>, hook: Option<inject::Hook>, hook_err: Option<String>, stamp: Option<std::time::SystemTime>, admin: (patch::State, Instant) }

fn human(v: i64) -> String {
    let (n, u) = UNITS.iter().rev().find(|u| v >= u.1).copied().unwrap_or(UNITS[0]);
    if u == 1 { format!("{v} {n}") } else { format!("{:.2} {n}", v as f64 / u as f64) }
}

fn grouped(v: i64) -> String {
    let s = v.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 { out.push(','); }
        out.push(c);
    }
    out
}

fn card(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new().fill(CARD).stroke(Stroke::new(1.0_f32, LINE)).corner_radius(CornerRadius::same(12)).inner_margin(Margin::same(16))
        .show(ui, |ui| { ui.set_width(ui.available_width()); add(ui) });
}

impl App {
    fn tick(&mut self) {
        let next = match &mut self.link {
            Link::Waiting(t) if t.elapsed() > Duration::from_secs(1) => match mem::Proc::open(EXE) {
                Some(p) => {
                    let (tx, rx) = channel();
                    std::thread::spawn(move || { let _ = tx.send(mem::Hall::find(p)); });
                    Some(Link::Scanning(rx))
                }
                None => Some(Link::Waiting(Instant::now())),
            },
            Link::Scanning(rx) => match rx.try_recv() {
                Ok(Ok(h)) => Some(Link::Ready(h)),
                Ok(Err(e)) => Some(Link::Failed(e, Instant::now())),
                Err(_) => None,
            },
            Link::Ready(h) if !h.p.alive() => Some(Link::Waiting(Instant::now())),
            Link::Failed(_, t) if t.elapsed() > Duration::from_secs(4) => Some(Link::Waiting(Instant::now())),
            _ => None,
        };
        if let Some(n) = next {
            if !matches!(n, Link::Ready(_)) { self.hook = None; self.hook_err = None; }
            self.link = n;
        }
        if let (Link::Ready(h), None, None) = (&self.link, &self.hook, &self.hook_err) {
            match inject::Hook::install(h.p.pid) { Ok(k) => self.hook = Some(k), Err(e) => self.hook_err = Some(e) }
        }
        // results written by the DLL (button or in-game F6/F7)
        let st = inject::result_stamp();
        if st != self.stamp {
            if let Ok(s) = std::fs::read_to_string(inject::result_path()) {
                let (ok, text) = s.split_once('\n').unwrap_or(("err", &s));
                self.msg = Some((text.trim().to_string(), ok == "ok", Instant::now()));
            }
            self.stamp = st;
        }
    }

    fn send(&mut self, cmd: usize) {
        match &self.hook {
            Some(h) if h.send(cmd) => {}
            _ => self.msg = Some((self.hook_err.clone().unwrap_or("Hook not ready".into()), false, Instant::now())),
        }
    }

    fn add(&mut self, d: i64) {
        if let Link::Ready(h) = &mut self.link {
            self.msg = Some(match h.add(d) {
                Ok(v) => (format!("Added {} → {}", human(d), human(v)), true, Instant::now()),
                Err(e) => (e.to_string(), false, Instant::now()),
            });
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.tick();
        ctx.request_repaint_after(Duration::from_millis(250));

        let (status, color, value) = match &mut self.link {
            Link::Ready(h) => match h.get() {
                Ok(v) => ("Attached".to_string(), ACCENT, Some(v)),
                Err(e) => (e.to_string(), WARN, None),
            },
            Link::Scanning(_) => ("Scanning game memory…".into(), WARN, None),
            Link::Failed(e, _) => (e.clone(), WARN, None),
            Link::Waiting(_) => ("Waiting for the game".into(), MUTED, None),
        };

        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(Margin::same(18))).show(ctx, |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(8.0, 10.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Untangle Trainer").size(18.0).strong().color(Color32::WHITE));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(&status).color(color).size(12.5));
                    ui.label(RichText::new("●").color(color).size(10.0));
                });
            });

            card(ui, |ui| {
                ui.label(RichText::new("Data balance").color(MUTED).size(12.5));
                match value {
                    Some(v) => {
                        ui.label(RichText::new(human(v)).size(34.0).strong().color(Color32::WHITE));
                        ui.label(RichText::new(format!("{} bytes", grouped(v))).color(MUTED).size(12.0).monospace());
                    }
                    None => { ui.label(RichText::new("—").size(34.0).color(LINE)); ui.label(" "); }
                }
            });

            let ready = value.is_some();
            card(ui, |ui| {
                ui.add_enabled_ui(ready, |ui| {
                    ui.label(RichText::new("Add data").color(MUTED).size(12.5));
                    ui.horizontal(|ui| {
                        let r = ui.add(egui::TextEdit::singleline(&mut self.amount).desired_width(90.0).font(egui::TextStyle::Heading));
                        for (i, (n, _)) in UNITS.iter().enumerate() {
                            ui.selectable_value(&mut self.unit, i, RichText::new(*n).size(14.0));
                        }
                        let amt = self.amount.trim().parse::<f64>().ok().filter(|a| *a > 0.0).map(|a| (a * UNITS[self.unit].1 as f64).min(i64::MAX as f64) as i64);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let btn = egui::Button::new(RichText::new("Add").strong().color(BG).size(15.0)).fill(ACCENT).corner_radius(CornerRadius::same(8)).min_size(egui::vec2(64.0, 30.0));
                            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                            if (ui.add_enabled(amt.is_some(), btn).clicked() || enter) && amt.is_some() { self.add(amt.unwrap()); }
                        });
                    });
                    ui.horizontal(|ui| {
                        for (n, d) in QUICK {
                            if ui.add(egui::Button::new(RichText::new(n).size(13.0)).corner_radius(CornerRadius::same(8)).min_size(egui::vec2(0.0, 26.0))).clicked() { self.add(d); }
                        }
                    });
                });
            });

            card(ui, |ui| {
                ui.add_enabled_ui(ready && self.hook.is_some(), |ui| {
                    ui.label(RichText::new("Cables").color(MUTED).size(12.5));
                    ui.horizontal(|ui| {
                        let b = |t: &str| egui::Button::new(RichText::new(t).size(14.0)).corner_radius(CornerRadius::same(8)).min_size(egui::vec2(0.0, 30.0));
                        if ui.add(b("Plug held cable  (F6)")).clicked() { self.send(inject::CMD_PLUG_HELD); }
                        if ui.add(b("Zip-tie all  (F7)")).clicked() { self.send(inject::CMD_ZIP_ALL); }
                    });
                    if let Some(e) = &self.hook_err { ui.label(RichText::new(e).color(WARN).size(12.0)); }
                });
            });

            if self.admin.1.elapsed() > Duration::from_secs(2) { self.admin = (patch::state(), Instant::now()); }
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Admin panel (F10 in game)").color(MUTED).size(12.5));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (text, on) = match self.admin.0 {
                            patch::State::Off => ("Unlock", true),
                            patch::State::On => ("Lock again", false),
                            patch::State::OtherVersion => { ui.label(RichText::new("Unsupported game version").color(WARN).size(12.0)); return; }
                            patch::State::NotFound => { ui.label(RichText::new("Game folder not found").color(WARN).size(12.0)); return; }
                        };
                        if ui.add(egui::Button::new(RichText::new(text).size(14.0)).corner_radius(CornerRadius::same(8))).on_hover_text("Close the game first. Makes a backup (GameAssembly.dll.orig).").clicked() {
                            self.msg = Some(match patch::set(on) {
                                Ok(()) => (if on { "Admin panel unlocked: start the game and press F10".into() } else { "Admin panel locked again".into() }, true, Instant::now()),
                                Err(e) => (e, false, Instant::now()),
                            });
                            self.admin = (patch::state(), Instant::now());
                        }
                        if self.admin.0 == patch::State::On { ui.label(RichText::new("Unlocked").color(ACCENT).size(12.5)); }
                    });
                });
            });

            if let Some((m, ok, t)) = &self.msg {
                if t.elapsed() < Duration::from_secs(4) {
                    ui.label(RichText::new(m).color(if *ok { ACCENT } else { WARN }).size(12.5));
                }
            }
        });
    }
}

fn main() -> eframe::Result {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([470.0, 500.0]).with_resizable(false).with_title("Untangle Trainer"),
        ..Default::default()
    };
    eframe::run_native("Untangle Trainer", opts, Box::new(|cc| {
        let mut v = egui::Visuals::dark();
        v.panel_fill = BG;
        v.selection.bg_fill = ACCENT.gamma_multiply(0.35);
        v.selection.stroke = Stroke::new(1.0_f32, ACCENT);
        v.widgets.inactive.corner_radius = CornerRadius::same(8);
        v.widgets.hovered.corner_radius = CornerRadius::same(8);
        v.widgets.active.corner_radius = CornerRadius::same(8);
        v.extreme_bg_color = Color32::from_rgb(10, 12, 16);
        cc.egui_ctx.set_visuals(v);
        Ok(Box::new(App { link: Link::Waiting(Instant::now() - Duration::from_secs(5)), amount: "10".into(), unit: 3, msg: None, hook: None, hook_err: None, stamp: inject::result_stamp(), admin: (patch::state(), Instant::now()) }))
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fmt() {
        assert_eq!(human(816_166_214), "816.17 MB");
        assert_eq!(human(512), "512 B");
        assert_eq!(grouped(1_234_567), "1,234,567");
    }
}

#[cfg(test)]
mod live {
    // Read-only check against the running game: cargo test --release -- --ignored --nocapture
    #[test]
    #[ignore]
    fn read_balance() {
        let t = std::time::Instant::now();
        let p = crate::mem::Proc::open(crate::EXE).expect("game not running");
        let mut h = crate::mem::Hall::find(p).expect("resolve");
        println!("resolved in {:?}, balance = {:?}", t.elapsed(), h.get());
    }
}
