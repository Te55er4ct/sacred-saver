//! The Wayland side: monitors, idle timers, input, and the main loop.

use crate::gfx::{Canvas, Gfx, Moment};
use crate::session::{self, Place, Situation};
use crate::watch::Watch;
use sacred_saver_common::config::{self, Config};
use sacred_saver_common::scenes::Playlist;
use std::os::fd::AsRawFd;
use std::time::{Duration, Instant};
use wayland_client::backend::WaylandError;
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{
    wl_callback, wl_compositor, wl_keyboard, wl_output, wl_pointer, wl_region, wl_registry, wl_seat, wl_surface,
};
use wayland_client::{Connection, Dispatch, DispatchError, EventQueue, Proxy, QueueHandle, WEnum, delegate_noop};
use wayland_protocols::ext::idle_notify::v1::client::{ext_idle_notification_v1, ext_idle_notifier_v1};
use wayland_protocols::wp::fractional_scale::v1::client::{wp_fractional_scale_manager_v1, wp_fractional_scale_v1};
use wayland_protocols::wp::viewporter::client::{wp_viewport, wp_viewporter};
use wayland_protocols_wlr::layer_shell::v1::client::{zwlr_layer_shell_v1, zwlr_layer_surface_v1};

/// COSMIC's own protocol for drawing over its lock screen.
#[allow(clippy::all)]
mod cosmic_lock {
    use wayland_client;
    use wayland_protocols_wlr::layer_shell::v1::client::*;
    pub mod __interfaces {
        use wayland_protocols_wlr::layer_shell::v1::client::__interfaces::*;
        wayland_scanner::generate_interfaces!("protocols/cosmic-session-lock-layer-v1.xml");
    }
    use self::__interfaces::*;
    wayland_scanner::generate_client_code!("protocols/cosmic-session-lock-layer-v1.xml");
}
use cosmic_lock::cosmic_session_lock_layer_manager_v1 as lock_layer;

const FRAME: Duration = Duration::from_nanos(1_000_000_000 / 30);
const RECHECK: Duration = Duration::from_millis(950);
const MEDIA_RECHECK: Duration = Duration::from_secs(5);
/// Ignore input just after appearing, so a settling mouse does not close it.
const SETTLE: Duration = Duration::from_millis(700);
/// If drawing stalls this long the kernel ends the process, and the picture
/// goes away with it.
const STALL_SECONDS: u32 = 10;

type Result<T> = std::result::Result<T, String>;

struct Monitor {
    global: u32,
    output: wl_output::WlOutput,
    picture: Option<Picture>,
}

/// A monitor's overlay. Exists only while the saver is showing.
struct Picture {
    surface: wl_surface::WlSurface,
    layer: zwlr_layer_surface_v1::ZwlrLayerSurfaceV1,
    viewport: Option<wp_viewport::WpViewport>,
    fractional: Option<wp_fractional_scale_v1::WpFractionalScaleV1>,
    pending_frame: Option<wl_callback::WlCallback>,
    canvas: Option<Canvas>,
    size: Option<(u32, u32)>,
    scale120: u32,
    resized: bool,
}

struct Showing {
    place: Place,
    since: Instant,
    playlist: Playlist,
}

struct App {
    qh: QueueHandle<App>,
    compositor: Option<wl_compositor::WlCompositor>,
    seat: Option<wl_seat::WlSeat>,
    pointer: Option<wl_pointer::WlPointer>,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    layer_shell: Option<zwlr_layer_shell_v1::ZwlrLayerShellV1>,
    notifier: Option<ext_idle_notifier_v1::ExtIdleNotifierV1>,
    viewporter: Option<wp_viewporter::WpViewporter>,
    fractional: Option<wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1>,
    lock_layer: Option<lock_layer::CosmicSessionLockLayerManagerV1>,
    monitors: Vec<Monitor>,

    cfg: Config,
    gfx: Option<Gfx>,
    preview: bool,
    /// Preview just this scene.
    only_scene: Option<usize>,
    timers: Vec<ext_idle_notification_v1::ExtIdleNotificationV1>,
    config_watch: Option<Watch>,
    idle_lock: bool,
    idle_desktop: bool,
    showing: Option<Showing>,
    dismissed: bool,
    finished: bool,
    last_media_check: Option<Instant>,
    next_frame: Instant,
}

fn connect() -> Result<(Connection, EventQueue<App>, App)> {
    let conn = Connection::connect_to_env()
        .map_err(|e| format!("could not connect to the desktop (is this a Wayland session?): {e}"))?;
    let (globals, mut queue) =
        registry_queue_init::<App>(&conn).map_err(|e| format!("could not read the desktop's features: {e}"))?;
    let qh = queue.handle();
    let mut app = App {
        qh,
        compositor: None,
        seat: None,
        pointer: None,
        keyboard: None,
        layer_shell: None,
        notifier: None,
        viewporter: None,
        fractional: None,
        lock_layer: None,
        monitors: Vec::new(),
        cfg: Config::load(),
        gfx: None,
        preview: false,
        only_scene: None,
        timers: Vec::new(),
        config_watch: None,
        idle_lock: false,
        idle_desktop: false,
        showing: None,
        dismissed: false,
        finished: false,
        last_media_check: None,
        next_frame: Instant::now(),
    };
    for g in globals.contents().clone_list() {
        app.add_global(globals.registry(), g.name, &g.interface, g.version);
    }
    queue.roundtrip(&mut app).map_err(|e| format!("the desktop did not answer: {e}"))?;
    Ok((conn, queue, app))
}

pub fn check() -> Result<()> {
    let (_conn, _queue, app) = connect()?;
    let yes = |b: bool| if b { "yes" } else { "NO" };
    println!("Fullscreen overlay:   {}", yes(app.layer_shell.is_some()));
    println!("Idle detection:       {}", yes(app.notifier.is_some()));
    let lock = if app.lock_layer.is_some() { "yes" } else { "NO - update COSMIC (needs 1.9 or newer)" };
    println!("Show on lock screen:  {lock}");
    println!("Monitors found:       {}", app.monitors.len());
    let c = &app.cfg;
    println!(
        "Desktop delay {:.0}s, lock delay {:.0}s, brightness {:.2}, scene {:.0}s",
        c.desktop_delay, c.lock_delay, c.brightness, c.scene_seconds
    );
    Ok(())
}

/// Runs until the session ends or the preview is closed. `preview` is the
/// scene to preview, if a particular one was asked for.
pub fn run(preview: Option<Option<usize>>) -> Result<()> {
    let (conn, mut queue, mut app) = connect()?;
    app.preview = preview.is_some();
    app.only_scene = preview.flatten();
    app.main_loop(&conn, &mut queue)
}

impl App {
    fn add_global(&mut self, reg: &wl_registry::WlRegistry, name: u32, interface: &str, version: u32) {
        let qh = self.qh.clone();
        macro_rules! bind {
            ($field:ident, $proxy:ty, $max:expr) => {
                if interface == <$proxy>::interface().name && self.$field.is_none() {
                    self.$field = Some(reg.bind::<$proxy, _, _>(name, version.min($max), &qh, ()));
                }
            };
        }
        bind!(compositor, wl_compositor::WlCompositor, 4);
        bind!(seat, wl_seat::WlSeat, 1);
        bind!(layer_shell, zwlr_layer_shell_v1::ZwlrLayerShellV1, 1);
        bind!(notifier, ext_idle_notifier_v1::ExtIdleNotifierV1, 1);
        bind!(viewporter, wp_viewporter::WpViewporter, 1);
        bind!(fractional, wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1, 1);
        bind!(lock_layer, lock_layer::CosmicSessionLockLayerManagerV1, 1);
        if interface == wl_output::WlOutput::interface().name {
            let output = reg.bind::<wl_output::WlOutput, _, _>(name, 1, &qh, ());
            self.monitors.push(Monitor { global: name, output, picture: None });
            if let Some(s) = &self.showing {
                let picture = self.open_picture(name, s.place);
                self.monitors.last_mut().expect("just added").picture = picture;
            }
        }
    }

    fn main_loop(&mut self, conn: &Connection, queue: &mut EventQueue<App>) -> Result<()> {
        if self.compositor.is_none() || self.layer_shell.is_none() || self.seat.is_none() || self.notifier.is_none() {
            return Err("this desktop lacks a feature the screensaver needs".into());
        }
        self.gfx = Some(Gfx::wayland(conn)?);
        if self.preview {
            self.show(Place::Desktop);
        } else {
            // without the watch it still works, but new delays wait for a login
            self.config_watch = Watch::new(&config::folder(), config::FILE_NAME)
                .inspect_err(|e| eprintln!("sacred-saver: cannot watch the settings: {e}"))
                .ok();
            self.start_timers();
        }

        let mut last_decide: Option<Instant> = None;
        while !self.finished {
            // SAFETY: alarm has no memory effects.
            unsafe { libc::alarm(if self.showing.is_some() { STALL_SECONDS } else { 0 }) };
            if !self.pump(queue)? {
                return Ok(());
            }
            if self.showing.is_none() || self.dismissed || last_decide.is_none_or(|t| t.elapsed() >= RECHECK) {
                last_decide = Some(Instant::now());
                self.reconsider();
            }
            let now = Instant::now();
            if self.showing.is_some() && now >= self.next_frame {
                // step from the last due time, so small delays do not add up
                self.next_frame = (self.next_frame + FRAME).max(now);
                self.draw_all()?;
            }
        }
        let _ = queue.roundtrip(self);
        Ok(())
    }

    fn start_timers(&mut self) {
        for t in self.timers.drain(..) {
            t.destroy();
        }
        (self.idle_lock, self.idle_desktop) = (false, false);
        let (Some(seat), Some(notifier)) = (&self.seat, &self.notifier) else { return };
        for (place, delay) in [(Place::LockScreen, self.cfg.lock_delay), (Place::Desktop, self.cfg.desktop_delay)] {
            self.timers.push(notifier.get_idle_notification((delay * 1000.0) as u32, seat, &self.qh, place));
        }
    }

    fn settings_changed(&mut self) {
        let old = std::mem::replace(&mut self.cfg, Config::load());
        if (old.lock_delay, old.desktop_delay) != (self.cfg.lock_delay, self.cfg.desktop_delay) {
            self.start_timers();
        }
    }

    /// Waits for events, then handles them. False once the session has ended.
    fn pump(&mut self, queue: &mut EventQueue<App>) -> Result<bool> {
        let ended = |e: WaylandError| match e {
            WaylandError::Io(_) => Ok(false),
            WaylandError::Protocol(p) => Err(format!("the desktop rejected a request: {p}")),
        };
        let guard = loop {
            if let Some(guard) = queue.prepare_read() {
                break guard;
            }
            match queue.dispatch_pending(self) {
                Ok(_) => {}
                Err(DispatchError::Backend(e)) => return ended(e),
                Err(e) => return Err(e.to_string()),
            }
        };
        match queue.flush() {
            Ok(()) => {}
            Err(WaylandError::Io(e)) if e.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(e) => return ended(e),
        }
        let wait = match self.showing {
            // rounded up, so it never wakes just short of the next frame
            Some(_) => self.next_frame.saturating_duration_since(Instant::now()).as_millis() as i32 + 1,
            None if self.idle_lock || self.idle_desktop => 1000,
            None => -1,
        };
        let watch_fd = self.config_watch.as_ref().map_or(-1, |w| w.as_raw_fd()); // poll skips -1
        let mut fds = [guard.connection_fd().as_raw_fd(), watch_fd]
            .map(|fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 });
        // SAFETY: two valid pollfds, whose descriptors `guard` and `self` keep open.
        unsafe { libc::poll(fds.as_mut_ptr(), 2, wait) };
        if fds[0].revents != 0 {
            match guard.read() {
                Ok(_) => {}
                Err(WaylandError::Io(e)) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(e) => return ended(e),
            }
        } else {
            drop(guard);
        }
        if fds[1].revents != 0 && self.config_watch.as_mut().is_some_and(Watch::changed) {
            self.settings_changed();
        }
        match queue.dispatch_pending(self) {
            Ok(_) => Ok(true),
            Err(DispatchError::Backend(e)) => ended(e),
            Err(e) => Err(e.to_string()),
        }
    }

    fn reconsider(&mut self) {
        if self.preview {
            if self.dismissed {
                self.hide();
                self.finished = true;
            }
            return;
        }
        let d = session::decide(&Situation {
            locked: session::locked(),
            idle_lock: self.idle_lock,
            idle_desktop: self.idle_desktop,
            on_desktop: self.cfg.desktop,
            on_lock: self.cfg.lock_screen && self.lock_layer.is_some(),
            dismissed: self.dismissed,
            showing: self.showing.as_ref().map(|s| s.place),
        });
        self.dismissed = false;
        if d.hide {
            self.hide();
        }
        match d.show {
            Some(Place::LockScreen) => self.show(Place::LockScreen),
            Some(Place::Desktop) if self.last_media_check.is_none_or(|t| t.elapsed() > MEDIA_RECHECK) => {
                self.last_media_check = Some(Instant::now());
                if !session::media_playing() {
                    self.show(Place::Desktop);
                }
            }
            _ => {}
        }
    }

    fn show(&mut self, place: Place) {
        let playlist = match &self.only_scene {
            Some(i) => Playlist::shuffled(&[*i]),
            None => Playlist::shuffled(&self.cfg.scenes),
        };
        self.showing = Some(Showing { place, since: Instant::now(), playlist });
        self.dismissed = false;
        for i in 0..self.monitors.len() {
            self.monitors[i].picture = self.open_picture(self.monitors[i].global, place);
        }
        eprintln!("sacred-saver: showing ({place:?})");
    }

    fn hide(&mut self) {
        for i in 0..self.monitors.len() {
            self.close_picture(i);
        }
        if let Some(gfx) = &mut self.gfx {
            gfx.forget_art();
        }
        if self.showing.take().is_some() {
            eprintln!("sacred-saver: hidden");
        }
    }

    fn open_picture(&self, global: u32, place: Place) -> Option<Picture> {
        let monitor = self.monitors.iter().find(|m| m.global == global)?;
        let (compositor, shell, qh) = (self.compositor.as_ref()?, self.layer_shell.as_ref()?, &self.qh);
        let surface = compositor.create_surface(qh, ());
        // full sharpness on scaled displays
        let (viewport, fractional) = match (&self.viewporter, &self.fractional) {
            (Some(v), Some(f)) => (
                Some(v.get_viewport(&surface, qh, ())),
                Some(f.get_fractional_scale(&surface, qh, global)),
            ),
            _ => (None, None),
        };
        let layer = shell.get_layer_surface(
            &surface,
            Some(&monitor.output),
            zwlr_layer_shell_v1::Layer::Overlay,
            "sacred-saver".into(),
            qh,
            global,
        );
        layer.set_anchor(zwlr_layer_surface_v1::Anchor::all());
        layer.set_exclusive_zone(-1);
        match (place, &self.lock_layer) {
            (Place::LockScreen, Some(lock)) => {
                // picture only: typing and clicking still belong to the lock screen
                lock.set_show_on_lock(&layer);
                layer.set_keyboard_interactivity(zwlr_layer_surface_v1::KeyboardInteractivity::None);
                let nothing = compositor.create_region(qh, ());
                surface.set_input_region(Some(&nothing));
                nothing.destroy();
            }
            // on the desktop, swallow the key or click that wakes the screen
            _ => layer.set_keyboard_interactivity(zwlr_layer_surface_v1::KeyboardInteractivity::Exclusive),
        }
        surface.commit();
        Some(Picture {
            surface,
            layer,
            viewport,
            fractional,
            pending_frame: None,
            canvas: None,
            size: None,
            scale120: 120,
            resized: false,
        })
    }

    fn close_picture(&mut self, index: usize) {
        let Some(p) = self.monitors[index].picture.take() else { return };
        if let (Some(canvas), Some(gfx)) = (p.canvas, &self.gfx) {
            gfx.destroy_canvas(canvas);
        }
        if let Some(f) = p.fractional {
            f.destroy();
        }
        if let Some(v) = p.viewport {
            v.destroy();
        }
        p.layer.destroy();
        p.surface.destroy();
    }

    fn picture_mut(&mut self, global: u32) -> Option<&mut Picture> {
        self.monitors.iter_mut().find(|m| m.global == global)?.picture.as_mut()
    }

    fn draw_all(&mut self) -> Result<()> {
        let (Some(showing), Some(gfx)) = (&self.showing, &mut self.gfx) else { return Ok(()) };
        let seconds = showing.since.elapsed().as_secs_f64();
        let (scene, scene_time) = showing.playlist.at(seconds, self.cfg.scene_seconds);
        let moment = Moment {
            seconds,
            scene,
            scene_time,
            scene_seconds: self.cfg.scene_seconds,
            brightness: self.cfg.brightness,
        };
        for m in &mut self.monitors {
            let Some(p) = &mut m.picture else { continue };
            let Some((w, h)) = p.size else { continue };
            if p.pending_frame.is_some() {
                continue;
            }
            // without a viewport the buffer has to match the logical size
            let scale = if p.viewport.is_some() { p.scale120 } else { 120 };
            let (bw, bh) = (scaled(w, scale), scaled(h, scale));
            let canvas = match &mut p.canvas {
                Some(c) => {
                    if p.resized {
                        c.resize(bw, bh);
                    }
                    c
                }
                none => none.insert(gfx.create_canvas(p.surface.id(), bw, bh)?),
            };
            p.resized = false;
            gfx.select(canvas)?;
            if let Some(v) = &p.viewport {
                v.set_destination(w as i32, h as i32);
            }
            gfx.paint(bw, bh, &moment)?;
            p.pending_frame = Some(p.surface.frame(&self.qh, m.global));
            gfx.present(canvas)?;
        }
        Ok(())
    }

    fn woke(&mut self) {
        if self.showing.as_ref().is_some_and(|s| s.since.elapsed() > SETTLE) {
            self.dismissed = true;
        }
    }
}

fn scaled(logical: u32, scale120: u32) -> i32 {
    ((logical * scale120 + 60) / 120) as i32
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for App {
    fn event(
        app: &mut Self, reg: &wl_registry::WlRegistry, event: wl_registry::Event,
        _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>,
    ) {
        match event {
            wl_registry::Event::Global { name, interface, version } => app.add_global(reg, name, &interface, version),
            wl_registry::Event::GlobalRemove { name } => {
                if let Some(i) = app.monitors.iter().position(|m| m.global == name) {
                    app.close_picture(i);
                    app.monitors.remove(i);
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<zwlr_layer_surface_v1::ZwlrLayerSurfaceV1, u32> for App {
    fn event(
        app: &mut Self, layer: &zwlr_layer_surface_v1::ZwlrLayerSurfaceV1, event: zwlr_layer_surface_v1::Event,
        global: &u32, _: &Connection, _: &QueueHandle<Self>,
    ) {
        // a late event can belong to an overlay that has since been replaced
        let Some(i) = app.monitors.iter().position(|m| {
            m.global == *global && m.picture.as_ref().is_some_and(|p| p.layer == *layer)
        }) else {
            return;
        };
        match event {
            zwlr_layer_surface_v1::Event::Configure { serial, width, height } => {
                layer.ack_configure(serial);
                if let (true, Some(p)) = (width > 0 && height > 0, &mut app.monitors[i].picture) {
                    p.size = Some((width, height));
                    p.resized = true;
                }
            }
            zwlr_layer_surface_v1::Event::Closed => app.close_picture(i),
            _ => {}
        }
    }
}

impl Dispatch<wp_fractional_scale_v1::WpFractionalScaleV1, u32> for App {
    fn event(
        app: &mut Self, f: &wp_fractional_scale_v1::WpFractionalScaleV1, event: wp_fractional_scale_v1::Event,
        global: &u32, _: &Connection, _: &QueueHandle<Self>,
    ) {
        if let wp_fractional_scale_v1::Event::PreferredScale { scale } = event
            && let Some(p) = app.picture_mut(*global)
            && p.fractional.as_ref() == Some(f)
        {
            p.scale120 = scale;
            p.resized = true;
        }
    }
}

impl Dispatch<wl_callback::WlCallback, u32> for App {
    fn event(
        app: &mut Self, cb: &wl_callback::WlCallback, _: wl_callback::Event,
        global: &u32, _: &Connection, _: &QueueHandle<Self>,
    ) {
        if let Some(p) = app.picture_mut(*global)
            && p.pending_frame.as_ref() == Some(cb)
        {
            p.pending_frame = None;
        }
    }
}

impl Dispatch<ext_idle_notification_v1::ExtIdleNotificationV1, Place> for App {
    fn event(
        app: &mut Self, _: &ext_idle_notification_v1::ExtIdleNotificationV1, event: ext_idle_notification_v1::Event,
        place: &Place, _: &Connection, _: &QueueHandle<Self>,
    ) {
        let idle = matches!(event, ext_idle_notification_v1::Event::Idled);
        match place {
            Place::LockScreen => app.idle_lock = idle,
            Place::Desktop => app.idle_desktop = idle,
        }
        if !idle && app.showing.is_some() {
            app.dismissed = true;
        }
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for App {
    fn event(app: &mut Self, seat: &wl_seat::WlSeat, event: wl_seat::Event, _: &(), _: &Connection, qh: &QueueHandle<Self>) {
        let wl_seat::Event::Capabilities { capabilities: WEnum::Value(has) } = event else { return };
        // bound at version 1, which has no release request, so keep them once made
        if has.contains(wl_seat::Capability::Pointer) {
            app.pointer.get_or_insert_with(|| seat.get_pointer(qh, ()));
        } else {
            app.pointer = None;
        }
        if has.contains(wl_seat::Capability::Keyboard) {
            app.keyboard.get_or_insert_with(|| seat.get_keyboard(qh, ()));
        } else {
            app.keyboard = None;
        }
    }
}

impl Dispatch<wl_pointer::WlPointer, ()> for App {
    fn event(app: &mut Self, p: &wl_pointer::WlPointer, event: wl_pointer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match event {
            wl_pointer::Event::Enter { serial, .. } => p.set_cursor(serial, None, 0, 0),
            wl_pointer::Event::Motion { .. } | wl_pointer::Event::Button { .. } | wl_pointer::Event::Axis { .. } => app.woke(),
            _ => {}
        }
    }
}

impl Dispatch<wl_keyboard::WlKeyboard, ()> for App {
    fn event(app: &mut Self, _: &wl_keyboard::WlKeyboard, event: wl_keyboard::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_keyboard::Event::Key { state: WEnum::Value(wl_keyboard::KeyState::Pressed), .. } = event {
            app.woke();
        }
    }
}

delegate_noop!(App: wl_compositor::WlCompositor);
delegate_noop!(App: wl_region::WlRegion);
delegate_noop!(App: ignore wl_surface::WlSurface);
delegate_noop!(App: ignore wl_output::WlOutput);
delegate_noop!(App: zwlr_layer_shell_v1::ZwlrLayerShellV1);
delegate_noop!(App: ext_idle_notifier_v1::ExtIdleNotifierV1);
delegate_noop!(App: wp_viewporter::WpViewporter);
delegate_noop!(App: wp_viewport::WpViewport);
delegate_noop!(App: wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1);
delegate_noop!(App: lock_layer::CosmicSessionLockLayerManagerV1);

#[cfg(test)]
mod tests {
    #[test]
    fn scales_to_whole_pixels() {
        assert_eq!(super::scaled(1920, 120), 1920);
        assert_eq!(super::scaled(1536, 150), 1920);
        assert_eq!(super::scaled(1097, 210), 1920);
    }
}
