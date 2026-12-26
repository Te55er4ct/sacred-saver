//! OpenGL ES drawing, through EGL.

use sacred_saver_common::config::home;
use glow::HasContext;
use khronos_egl as egl;
use std::ffi::c_void;
use wayland_backend::client::ObjectId;
use wayland_client::Connection;
use wayland_egl::WlEglSurface;

const PLATFORM_WAYLAND: egl::Enum = 0x31D8;
const PLATFORM_SURFACELESS: egl::Enum = 0x31DD;
const BUILT_IN_ART: &str = include_str!("../assets/sacred.glsl");
const VERTEX: &str = "void main(){vec2 p=vec2((gl_VertexID<<1)&2,gl_VertexID&2);\
                      gl_Position=vec4(p*2.0-1.0,0,1);}";

type Result<T> = std::result::Result<T, String>;

/// What to draw: everything the artwork needs to know apart from screen size.
pub struct Moment {
    pub seconds: f64,
    pub scene: usize,
    pub scene_time: f64,
    pub scene_seconds: f64,
    pub brightness: f64,
}

struct Art {
    program: glow::Program,
    size: Option<glow::UniformLocation>,
    time: Option<glow::UniformLocation>,
    scene: Option<glow::UniformLocation>,
    scene_time: Option<glow::UniformLocation>,
    scene_length: Option<glow::UniformLocation>,
    bright: Option<glow::UniformLocation>,
}

pub struct Gfx {
    display: egl::Display,
    config: Option<egl::Config>,
    context: egl::Context,
    gl: glow::Context,
    art: Option<Art>,
}

/// One monitor's drawable. Must be passed to [`Gfx::destroy_canvas`] before
/// its Wayland surface is destroyed.
pub struct Canvas {
    egl: egl::Surface,
    window: WlEglSurface,
}

impl Canvas {
    pub fn resize(&self, w: i32, h: i32) {
        self.window.resize(w, h, 0, 0);
    }
}

impl Gfx {
    pub fn wayland(conn: &Connection) -> Result<Self> {
        let native = conn.backend().display_ptr().cast::<c_void>();
        // SAFETY: the pointer is the live wl_display that `conn` owns, and the
        // caller keeps the connection for as long as this Gfx.
        unsafe { Self::new(PLATFORM_WAYLAND, native, egl::WINDOW_BIT) }
    }

    pub fn offscreen() -> Result<Self> {
        // SAFETY: the surfaceless platform takes the default (null) display.
        unsafe { Self::new(PLATFORM_SURFACELESS, egl::DEFAULT_DISPLAY, 0) }
    }

    unsafe fn new(platform: egl::Enum, native: *mut c_void, surface_bit: egl::Int) -> Result<Self> {
        let e = &egl::API;
        let display = unsafe { e.get_platform_display(platform, native, &[egl::ATTRIB_NONE]) }
            .map_err(|x| format!("could not open the graphics display: {x}"))?;
        e.initialize(display).map_err(|x| format!("could not start EGL: {x}"))?;
        e.bind_api(egl::OPENGL_ES_API).map_err(|x| format!("no OpenGL ES: {x}"))?;
        let wanted = [
            egl::SURFACE_TYPE, surface_bit,
            egl::RENDERABLE_TYPE, egl::OPENGL_ES3_BIT,
            egl::RED_SIZE, 8, egl::GREEN_SIZE, 8, egl::BLUE_SIZE, 8,
            egl::NONE,
        ];
        let config = e
            .choose_first_config(display, &wanted)
            .ok()
            .flatten()
            .ok_or("no usable EGL config")?;
        let context = e
            .create_context(display, config, None, &[egl::CONTEXT_MAJOR_VERSION, 3, egl::NONE])
            .map_err(|x| format!("could not create an OpenGL ES 3 context: {x}"))?;
        e.make_current(display, None, None, Some(context))
            .map_err(|x| format!("could not use the graphics context: {x}"))?;
        // SAFETY: the context is current, and EGL returns valid GL entry points.
        let gl = unsafe {
            glow::Context::from_loader_function(|name| {
                e.get_proc_address(name).map_or(std::ptr::null(), |f| f as *const c_void)
            })
        };
        Ok(Self { display, config: Some(config), context, gl, art: None })
    }

    pub fn create_canvas(&self, surface: ObjectId, w: i32, h: i32) -> Result<Canvas> {
        let window = WlEglSurface::new(surface, w, h).map_err(|x| format!("no drawing surface: {x}"))?;
        let config = self.config.ok_or("no usable EGL config")?;
        // SAFETY: `window` is a valid wl_egl_window and is stored beside the
        // EGL surface, which is destroyed first.
        let egl = unsafe {
            egl::API.create_platform_window_surface(
                self.display, config, window.ptr().cast_mut().cast(), &[egl::ATTRIB_NONE],
            )
        }
        .map_err(|x| format!("could not create a drawing surface: {x}"))?;
        Ok(Canvas { egl, window })
    }

    pub fn destroy_canvas(&self, canvas: Canvas) {
        let _ = egl::API.make_current(self.display, None, None, Some(self.context));
        let _ = egl::API.destroy_surface(self.display, canvas.egl);
        drop(canvas.window);
    }

    /// Makes the canvas the target of the next [`Gfx::paint`].
    pub fn select(&self, canvas: &Canvas) -> Result<()> {
        egl::API
            .make_current(self.display, Some(canvas.egl), Some(canvas.egl), Some(self.context))
            .map_err(|x| format!("lost the graphics context: {x}"))?;
        // frames are paced by the compositor's callbacks, so never block here
        egl::API.swap_interval(self.display, 0).map_err(|x| format!("could not set frame pacing: {x}"))
    }

    pub fn present(&self, canvas: &Canvas) -> Result<()> {
        egl::API
            .swap_buffers(self.display, canvas.egl)
            .map_err(|x| format!("could not present a frame: {x}"))
    }

    pub fn paint(&mut self, w: i32, h: i32, m: &Moment) -> Result<()> {
        if self.art.is_none() {
            self.art = Some(self.load_art()?);
        }
        let (gl, art) = (&self.gl, self.art.as_ref().expect("loaded above"));
        // SAFETY: the context is current and every handle belongs to it.
        unsafe {
            gl.viewport(0, 0, w, h);
            gl.use_program(Some(art.program));
            gl.uniform_2_f32(art.size.as_ref(), w as f32, h as f32);
            gl.uniform_1_f32(art.time.as_ref(), m.seconds as f32);
            gl.uniform_1_i32(art.scene.as_ref(), m.scene as i32);
            gl.uniform_1_f32(art.scene_time.as_ref(), m.scene_time as f32);
            gl.uniform_1_f32(art.scene_length.as_ref(), m.scene_seconds as f32);
            gl.uniform_1_f32(art.bright.as_ref(), m.brightness as f32);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
        }
        Ok(())
    }

    /// Drops the artwork, so that the next showing picks up any edits to it.
    pub fn forget_art(&mut self) {
        if let Some(art) = self.art.take() {
            let _ = egl::API.make_current(self.display, None, None, Some(self.context));
            // SAFETY: the program belongs to the context that is now current.
            unsafe { self.gl.delete_program(art.program) };
        }
    }

    /// The C version's `sacred.glsl` has different inputs, hence the new name.
    /// The user's own artwork file if there is one that works, otherwise the
    /// copy built into the program.
    fn load_art(&self) -> Result<Art> {
        let path = home().join(".local/share/sacred-saver/custom.glsl");
        if let Ok(source) = std::fs::read_to_string(&path) {
            match self.build(&source) {
                Ok(art) => return Ok(art),
                Err(e) => eprintln!("sacred-saver: using the built-in artwork, {} has an error:\n{e}", path.display()),
            }
        }
        self.build(BUILT_IN_ART)
    }

    fn build(&self, fragment: &str) -> Result<Art> {
        let gl = &self.gl;
        // SAFETY: a context is current; handles are created and used here only.
        unsafe {
            let vs = self.compile(glow::VERTEX_SHADER, VERTEX)?;
            let fs = match self.compile(glow::FRAGMENT_SHADER, fragment) {
                Ok(fs) => fs,
                Err(e) => {
                    gl.delete_shader(vs);
                    return Err(e);
                }
            };
            let program = gl.create_program()?;
            gl.attach_shader(program, vs);
            gl.attach_shader(program, fs);
            gl.link_program(program);
            gl.delete_shader(vs);
            gl.delete_shader(fs);
            if !gl.get_program_link_status(program) {
                let log = gl.get_program_info_log(program);
                gl.delete_program(program);
                return Err(log);
            }
            let at = |name| gl.get_uniform_location(program, name);
            Ok(Art {
                program,
                size: at("uSize"),
                time: at("uTime"),
                scene: at("uScene"),
                scene_time: at("uSceneTime"),
                scene_length: at("uSceneLength"),
                bright: at("uBright"),
            })
        }
    }

    unsafe fn compile(&self, kind: u32, body: &str) -> Result<glow::Shader> {
        let gl = &self.gl;
        unsafe {
            let shader = gl.create_shader(kind)?;
            gl.shader_source(shader, &format!("#version 300 es\n{body}"));
            gl.compile_shader(shader);
            if gl.get_shader_compile_status(shader) {
                return Ok(shader);
            }
            let log = gl.get_shader_info_log(shader);
            gl.delete_shader(shader);
            Err(log)
        }
    }

    /// Draws one frame in memory. Returns RGB rows, top row first.
    pub fn snapshot(&mut self, w: u16, h: u16, m: &Moment) -> Result<Vec<u8>> {
        let (iw, ih) = (i32::from(w), i32::from(h));
        let row = usize::from(w) * 4;
        let mut rgba = vec![0u8; row * usize::from(h)];
        // SAFETY: a context is current, and `rgba` is exactly w * h * 4 bytes.
        let (fbo, target) = unsafe {
            let gl = &self.gl;
            let target = gl.create_renderbuffer()?;
            gl.bind_renderbuffer(glow::RENDERBUFFER, Some(target));
            gl.renderbuffer_storage(glow::RENDERBUFFER, glow::RGBA8, iw, ih);
            let fbo = gl.create_framebuffer()?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            gl.framebuffer_renderbuffer(
                glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::RENDERBUFFER, Some(target),
            );
            if gl.check_framebuffer_status(glow::FRAMEBUFFER) != glow::FRAMEBUFFER_COMPLETE {
                return Err("could not create an off-screen picture".into());
            }
            (fbo, target)
        };
        self.paint(iw, ih, m)?;
        // SAFETY: as above.
        unsafe {
            let gl = &self.gl;
            gl.read_pixels(
                0, 0, iw, ih, glow::RGBA, glow::UNSIGNED_BYTE,
                glow::PixelPackData::Slice(Some(&mut rgba)),
            );
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            gl.delete_framebuffer(fbo);
            gl.delete_renderbuffer(target);
        }
        Ok(rgba.chunks_exact(row).rev().flat_map(|r| r.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]])).collect())
    }
}
