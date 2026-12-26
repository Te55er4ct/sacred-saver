//! Sacred Saver's settings window. It only edits `~/.config/sacred-saver.conf`;
//! the screensaver notices the change and applies it straight away.

use cosmic::app::{Core, Settings, Task};
use cosmic::iced::{Alignment, Length, Size};
use cosmic::widget::{self, image, settings};
use cosmic::{Application, ApplicationExt, Element, executor};
use sacred_saver_common::config::Config;
use sacred_saver_common::scenes::SCENES;
use std::process::{Child, Command};

const DELAYS: [u32; 10] = [15, 30, 60, 120, 180, 300, 600, 900, 1200, 1800];
const LENGTHS: [u32; 7] = [30, 45, 75, 120, 180, 300, 600];

macro_rules! thumbnails {
    ($($key:literal)*) => { [$(include_bytes!(concat!("../thumbnails/", $key, ".png")).as_slice()),*] };
}
/// In the same order as `SCENES`.
static THUMBNAILS: [&[u8]; SCENES.len()] = thumbnails!(
    "flower" "metatron" "sunflower" "julia" "pi" "sri_yantra" "torus" "solids" "golden" "stars" "quasicrystal"
);

fn main() -> cosmic::iced::Result {
    let settings = Settings::default()
        .size(Size::new(720.0, 860.0))
        .size_limits(cosmic::iced::Limits::NONE.min_width(420.0).min_height(320.0));
    cosmic::app::run::<App>(settings, ())
}

/// A drop-down of durations. A value set by hand in the file gets its own entry.
struct Durations {
    seconds: Vec<u32>,
    labels: Vec<String>,
}

impl Durations {
    fn new(presets: &[u32], current: f64) -> Self {
        let mut seconds = presets.to_vec();
        let current = current.round() as u32;
        if let Err(at) = seconds.binary_search(&current) {
            seconds.insert(at, current);
        }
        let labels = seconds.iter().map(|s| describe(*s)).collect();
        Self { seconds, labels }
    }

    fn position(&self, value: f64) -> Option<usize> {
        self.seconds.iter().position(|s| *s == value.round() as u32)
    }
}

fn describe(seconds: u32) -> String {
    let plural = |n: u32, unit: &str| format!("{n} {unit}{}", if n == 1 { "" } else { "s" });
    match (seconds / 60, seconds % 60) {
        (0, s) => plural(s, "second"),
        (m, 0) => plural(m, "minute"),
        (m, s) => format!("{m} min {s} s"),
    }
}

struct App {
    core: Core,
    cfg: Config,
    desktop_delays: Durations,
    lock_delays: Durations,
    lengths: Durations,
    pictures: Vec<Option<image::Handle>>,
    preview: Option<Child>,
    problem: Option<String>,
}

#[derive(Debug, Clone)]
enum Message {
    Desktop(bool),
    DesktopDelay(usize),
    LockScreen(bool),
    LockDelay(usize),
    Brightness(u8),
    Save,
    SceneLength(usize),
    Scene(usize, bool),
    Preview(Option<usize>),
}

impl Application for App {
    type Executor = executor::Default;
    type Flags = ();
    type Message = Message;
    const APP_ID: &'static str = "sacred-saver-settings";

    fn core(&self) -> &Core {
        &self.core
    }

    fn core_mut(&mut self) -> &mut Core {
        &mut self.core
    }

    fn init(core: Core, (): ()) -> (Self, Task<Message>) {
        let cfg = Config::load();
        let mut app = Self {
            core,
            desktop_delays: Durations::new(&DELAYS, cfg.desktop_delay),
            lock_delays: Durations::new(&DELAYS, cfg.lock_delay),
            lengths: Durations::new(&LENGTHS, cfg.scene_seconds),
            pictures: THUMBNAILS.iter().map(|png| decode(png)).collect(),
            cfg,
            preview: None,
            problem: None,
        };
        app.set_header_title("Screensaver".into());
        let title = match app.core.main_window_id() {
            Some(id) => app.set_window_title("Screensaver".into(), id),
            None => Task::none(),
        };
        (app, title)
    }

    fn header_end(&self) -> Vec<Element<'_, Message>> {
        vec![widget::button::suggested("Preview").on_press(Message::Preview(None)).into()]
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Desktop(on) => self.cfg.desktop = on,
            Message::LockScreen(on) => self.cfg.lock_screen = on,
            Message::DesktopDelay(i) => self.cfg.desktop_delay = f64::from(self.desktop_delays.seconds[i]),
            Message::LockDelay(i) => self.cfg.lock_delay = f64::from(self.lock_delays.seconds[i]),
            Message::SceneLength(i) => self.cfg.scene_seconds = f64::from(self.lengths.seconds[i]),
            Message::Brightness(percent) => {
                // saved when the slider is let go
                self.cfg.brightness = f64::from(percent) / 100.0;
                return Task::none();
            }
            Message::Scene(i, on) => {
                self.cfg.scenes.retain(|s| *s != i);
                if on {
                    self.cfg.scenes.push(i);
                    self.cfg.scenes.sort_unstable();
                }
            }
            Message::Save => {}
            Message::Preview(scene) => {
                self.start_preview(scene);
                return Task::none();
            }
        }
        self.problem = self.cfg.save().err().map(|e| format!("Your changes could not be saved: {e}"));
        Task::none()
    }

    fn view(&self) -> Element<'_, Message> {
        let spacing = cosmic::theme::spacing();
        let cfg = &self.cfg;

        let when = settings::section()
            .title("When it appears")
            .add(settings::item::builder("On the desktop").toggler(cfg.desktop, Message::Desktop))
            .add_maybe(cfg.desktop.then(|| {
                settings::item::builder("Desktop delay")
                    .description("Time without any activity. It waits while a video is playing.")
                    .control(widget::dropdown(
                        &self.desktop_delays.labels,
                        self.desktop_delays.position(cfg.desktop_delay),
                        Message::DesktopDelay,
                    ))
            }))
            .add(settings::item::builder("On the lock screen").toggler(cfg.lock_screen, Message::LockScreen))
            .add_maybe(cfg.lock_screen.then(|| {
                settings::item::builder("Lock screen delay").control(widget::dropdown(
                    &self.lock_delays.labels,
                    self.lock_delays.position(cfg.lock_delay),
                    Message::LockDelay,
                ))
            }));

        let percent = (cfg.brightness * 100.0).round() as u8;
        let slider = widget::slider(5..=100, percent, Message::Brightness)
            .step(5u8)
            .on_release(Message::Save)
            .width(Length::Fixed(220.0));
        let look = settings::section()
            .title("Appearance")
            .add(
                settings::item::builder("Brightness").control(
                    widget::row::with_capacity(2)
                        .push(widget::text::body(format!("{percent}%")))
                        .push(slider)
                        .align_y(Alignment::Center)
                        .spacing(spacing.space_s),
                ),
            )
            .add(settings::item::builder("Time per scene").control(widget::dropdown(
                &self.lengths.labels,
                self.lengths.position(cfg.scene_seconds),
                Message::SceneLength,
            )));

        let mut scenes = settings::section().title("Scenes");
        for (i, scene) in SCENES.iter().enumerate() {
            let on = cfg.scenes.contains(&i);
            // the last one stays on, so there is always something to show
            let only = on && cfg.scenes.len() == 1;
            let mut item = settings::item::builder(scene.name);
            if let Some(picture) = &self.pictures[i] {
                item = item.icon(widget::image(picture.clone()).width(Length::Fixed(112.0)).height(Length::Fixed(63.0)));
            }
            scenes = scenes.add(
                item.control(
                    widget::row::with_capacity(2)
                        .push(
                            widget::button::icon(widget::icon::from_name("media-playback-start-symbolic"))
                                .tooltip("Preview this scene")
                                .on_press(Message::Preview(Some(i))),
                        )
                        .push(
                            widget::toggler(on)
                                .on_toggle_maybe((!only).then_some(move |on| Message::Scene(i, on))),
                        )
                        .align_y(Alignment::Center)
                        .spacing(spacing.space_s),
                ),
            );
        }

        let mut page = Vec::with_capacity(4);
        if let Some(problem) = &self.problem {
            page.push(widget::text::body(problem).class(cosmic::theme::Text::Accent).into());
        }
        page.extend([when.into(), look.into(), scenes.into()]);
        let page = widget::container(settings::view_column(page))
            .max_width(720.0)
            .padding([0, spacing.space_m, spacing.space_l, spacing.space_m]);
        widget::scrollable(widget::container(page).center_x(Length::Fill)).height(Length::Fill).into()
    }
}

impl App {
    fn start_preview(&mut self, scene: Option<usize>) {
        // one at a time; this also clears away the previous one once it closes
        if let Some(child) = &mut self.preview
            && matches!(child.try_wait(), Ok(None))
        {
            return;
        }
        // the copy next to this program first, then whichever one is installed
        let beside = std::env::current_exe().ok().map(|p| p.with_file_name("sacred-saver")).filter(|p| p.exists());
        let mut command = Command::new(beside.unwrap_or_else(|| "sacred-saver".into()));
        command.arg("preview");
        if let Some(i) = scene {
            command.arg(SCENES[i].key);
        }
        match command.spawn() {
            Ok(child) => (self.preview, self.problem) = (Some(child), None),
            Err(e) => self.problem = Some(format!("The preview could not start: {e}")),
        }
    }
}

/// The toolkit is built without picture codecs, so unpack to plain pixels here.
fn decode(bytes: &[u8]) -> Option<image::Handle> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().ok()?;
    let mut rgb = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut rgb).ok()?;
    if info.color_type != png::ColorType::Rgb || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    let rgba: Vec<u8> = rgb[..info.buffer_size()].chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect();
    Some(image::Handle::from_rgba(info.width, info.height, rgba))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_thumbnail_opens() {
        assert!(THUMBNAILS.iter().all(|png| decode(png).is_some()));
    }

    #[test]
    fn a_hand_written_delay_is_kept() {
        let d = Durations::new(&DELAYS, 95.0);
        assert_eq!(d.labels[d.position(95.0).unwrap()], "1 min 35 s");
        assert_eq!(Durations::new(&DELAYS, 60.0).seconds, DELAYS);
        assert_eq!((describe(60), describe(30)), ("1 minute".into(), "30 seconds".into()));
    }
}
