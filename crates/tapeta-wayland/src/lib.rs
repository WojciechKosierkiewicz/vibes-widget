//! Wayland integration: a `wlr-layer-shell` surface on a chosen output,
//! below all windows, with no keyboard focus and an empty input region
//! (click-through).
//!
//! The only crate that talks to the compositor. Drawing is delegated to a
//! callback that receives a raw ARGB8888 buffer.

use std::time::Duration;

use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState, Region},
    delegate_registry,
    output::{OutputHandler, OutputState},
    reexports::{
        calloop::{
            EventLoop,
            timer::{TimeoutAction, Timer},
        },
        calloop_wayland_source::WaylandSource,
        client::{
            Connection, QueueHandle,
            globals::registry_queue_init,
            protocol::{wl_output, wl_shm, wl_surface},
        },
    },
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    shell::{
        WaylandSurface,
        wlr_layer::{
            Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
            LayerSurfaceConfigure,
        },
    },
    shm::{
        Shm, ShmHandler,
        slot::{Buffer, SlotPool},
    },
};

/// Errors from setting up or running the Wayland surface.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// No Wayland compositor to connect to.
    #[error("cannot connect to Wayland: {0}")]
    Connect(#[from] smithay_client_toolkit::reexports::client::ConnectError),
    /// A required global (protocol) is missing.
    #[error("compositor does not provide {0}")]
    MissingGlobal(&'static str),
    /// The requested output name does not exist.
    #[error("output {wanted:?} not found; available: {available:?}")]
    OutputNotFound {
        /// Requested name.
        wanted: String,
        /// Names the compositor reported.
        available: Vec<String>,
    },
    /// Any other protocol or event-loop failure.
    #[error("wayland error: {0}")]
    Other(String),
}

/// Which layer-shell layer to place the surface in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayerKind {
    /// Same level as the desktop wallpaper.
    Background,
    /// Above the wallpaper, below normal windows.
    Bottom,
}

/// Information about one connected monitor.
#[derive(Debug, Clone)]
pub struct OutputDesc {
    /// Connector name, e.g. `HDMI-A-2`.
    pub name: String,
    /// Monitor model as reported by EDID.
    pub model: String,
    /// Logical size (after rotation and scaling), if known.
    pub logical_size: Option<(i32, i32)>,
}

/// What to show and where.
#[derive(Debug, Clone)]
pub struct Options {
    /// Output connector name. `None` lets the compositor choose.
    pub output: Option<String>,
    /// Layer to use.
    pub layer: LayerKind,
    /// How often to redraw.
    pub tick: Duration,
}

/// A frame to draw into.
pub struct Frame<'a> {
    /// ARGB8888 little-endian pixels, `width * height * 4` bytes.
    pub pixels: &'a mut [u8],
    /// Width in pixels.
    pub width: usize,
    /// Height in pixels.
    pub height: usize,
    /// Name of the output the surface was placed on.
    pub output: &'a str,
}

/// Lists the outputs the compositor knows about.
///
/// # Errors
///
/// Returns an error if the Wayland connection fails.
pub fn list_outputs() -> Result<Vec<OutputDesc>, Error> {
    let conn = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<Probe>(&conn).map_err(other)?;
    let qh = queue.handle();
    let mut probe = Probe {
        registry: RegistryState::new(&globals),
        outputs: OutputState::new(&globals, &qh),
    };
    queue.roundtrip(&mut probe).map_err(other)?;
    queue.roundtrip(&mut probe).map_err(other)?;
    Ok(describe(&probe.outputs))
}

/// Opens the surface and calls `draw` on every tick until the surface is closed.
///
/// # Errors
///
/// Returns an error if the compositor lacks layer-shell / shm, the output
/// does not exist, or the connection breaks.
pub fn run<F>(options: &Options, draw: F) -> Result<(), Error>
where
    F: FnMut(Frame<'_>) + 'static,
{
    let conn = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<App>(&conn).map_err(other)?;
    let qh = queue.handle();

    let compositor =
        CompositorState::bind(&globals, &qh).map_err(|_| Error::MissingGlobal("wl_compositor"))?;
    let layer_shell =
        LayerShell::bind(&globals, &qh).map_err(|_| Error::MissingGlobal("wlr_layer_shell"))?;
    let shm = Shm::bind(&globals, &qh).map_err(|_| Error::MissingGlobal("wl_shm"))?;

    let mut app = App {
        registry: RegistryState::new(&globals),
        outputs: OutputState::new(&globals, &qh),
        shm,
        pool: None,
        buffer: None,
        layer: None,
        width: 0,
        height: 0,
        output_name: String::new(),
        configured: false,
        closed: false,
        draw: Box::new(draw),
    };
    // Two roundtrips: one to bind outputs, one to receive their names.
    queue.roundtrip(&mut app).map_err(other)?;
    queue.roundtrip(&mut app).map_err(other)?;

    let target = match &options.output {
        Some(wanted) => {
            let found = app.outputs.outputs().find(|o| {
                app.outputs.info(o).and_then(|i| i.name).as_deref() == Some(wanted.as_str())
            });
            let Some(found) = found else {
                return Err(Error::OutputNotFound {
                    wanted: wanted.clone(),
                    available: describe(&app.outputs).into_iter().map(|o| o.name).collect(),
                });
            };
            app.output_name.clone_from(wanted);
            Some(found)
        }
        None => None,
    };

    let surface = compositor.create_surface(&qh);
    let layer = match options.layer {
        LayerKind::Background => Layer::Background,
        LayerKind::Bottom => Layer::Bottom,
    };
    let layer =
        layer_shell.create_layer_surface(&qh, surface, layer, Some("tapeta"), target.as_ref());
    layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
    layer.set_size(0, 0);
    // -1: ignore other surfaces' exclusive zones (panels) and cover the whole output.
    layer.set_exclusive_zone(-1);
    layer.set_keyboard_interactivity(KeyboardInteractivity::None);
    // Empty input region: pointer events pass through to whatever is below.
    let empty = Region::new(&compositor).map_err(|_| Error::MissingGlobal("wl_compositor"))?;
    layer.set_input_region(Some(empty.wl_region()));
    layer.commit();
    app.layer = Some(layer);

    let mut event_loop: EventLoop<'_, App> = EventLoop::try_new().map_err(other)?;
    WaylandSource::new(conn, queue)
        .insert(event_loop.handle())
        .map_err(other)?;
    let tick = options.tick;
    event_loop
        .handle()
        .insert_source(Timer::from_duration(tick), move |_, (), app| {
            app.redraw();
            TimeoutAction::ToDuration(tick)
        })
        .map_err(other)?;

    while !app.closed {
        event_loop.dispatch(None, &mut app).map_err(other)?;
    }
    drop(empty);
    Ok(())
}

fn other(e: impl std::fmt::Display) -> Error {
    Error::Other(e.to_string())
}

fn describe(outputs: &OutputState) -> Vec<OutputDesc> {
    outputs
        .outputs()
        .filter_map(|o| outputs.info(&o))
        .map(|i| OutputDesc {
            name: i.name.unwrap_or_else(|| "?".into()),
            model: i.model,
            logical_size: i.logical_size,
        })
        .collect()
}

/// Minimal state used only to enumerate outputs.
struct Probe {
    registry: RegistryState,
    outputs: OutputState,
}

struct App {
    registry: RegistryState,
    outputs: OutputState,
    shm: Shm,
    pool: Option<SlotPool>,
    buffer: Option<Buffer>,
    layer: Option<LayerSurface>,
    width: u32,
    height: u32,
    output_name: String,
    configured: bool,
    closed: bool,
    draw: Box<dyn FnMut(Frame<'_>)>,
}

impl App {
    fn redraw(&mut self) {
        if !self.configured || self.width == 0 || self.height == 0 {
            return;
        }
        let Some(layer) = &self.layer else { return };
        let (Ok(w), Ok(h)) = (i32::try_from(self.width), i32::try_from(self.height)) else {
            return;
        };
        let stride = w * 4;
        let len = usize::try_from(stride * h).unwrap_or(0);

        let pool = match &mut self.pool {
            Some(p) => p,
            None => match SlotPool::new(len, &self.shm) {
                Ok(p) => self.pool.insert(p),
                Err(e) => {
                    tracing::error!("cannot create shm pool: {e}");
                    return;
                }
            },
        };

        // Reuse the buffer unless the compositor still holds it or the size changed.
        let reusable = self
            .buffer
            .as_ref()
            .is_some_and(|b| b.height() == h && b.stride() == stride);
        if !reusable || self.buffer.as_ref().and_then(|b| pool.canvas(b)).is_none() {
            match pool.create_buffer(w, h, stride, wl_shm::Format::Argb8888) {
                Ok((buffer, _)) => self.buffer = Some(buffer),
                Err(e) => {
                    tracing::error!("cannot create buffer: {e}");
                    return;
                }
            }
        }
        let Some(buffer) = &self.buffer else { return };
        let Some(pixels) = pool.canvas(buffer) else {
            return;
        };

        (self.draw)(Frame {
            pixels,
            width: self.width as usize,
            height: self.height as usize,
            output: &self.output_name,
        });

        let surface = layer.wl_surface();
        surface.damage_buffer(0, 0, w, h);
        if let Err(e) = buffer.attach_to(surface) {
            tracing::error!("cannot attach buffer: {e}");
            return;
        }
        layer.commit();
    }
}

impl CompositorHandler for App {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: i32,
    ) {
    }

    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }

    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {}

    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        output: &wl_output::WlOutput,
    ) {
        if let Some(name) = self.outputs.info(output).and_then(|i| i.name) {
            tracing::info!("surface entered output {name}");
            self.output_name = name;
        }
    }

    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
}

impl LayerShellHandler for App {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &LayerSurface) {
        self.closed = true;
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _: u32,
    ) {
        (self.width, self.height) = configure.new_size;
        tracing::info!("configured {}x{}", self.width, self.height);
        self.configured = true;
        self.redraw();
    }
}

macro_rules! impl_outputs {
    ($t:ty) => {
        impl OutputHandler for $t {
            fn output_state(&mut self) -> &mut OutputState {
                &mut self.outputs
            }
            fn new_output(
                &mut self,
                _: &Connection,
                _: &QueueHandle<Self>,
                _: wl_output::WlOutput,
            ) {
            }
            fn update_output(
                &mut self,
                _: &Connection,
                _: &QueueHandle<Self>,
                _: wl_output::WlOutput,
            ) {
            }
            fn output_destroyed(
                &mut self,
                _: &Connection,
                _: &QueueHandle<Self>,
                _: wl_output::WlOutput,
            ) {
            }
        }

        impl ProvidesRegistryState for $t {
            fn registry(&mut self) -> &mut RegistryState {
                &mut self.registry
            }
            registry_handlers![OutputState];
        }

        delegate_registry!($t);
        smithay_client_toolkit::delegate_dispatch2!($t);
    };
}

impl_outputs!(App);
impl_outputs!(Probe);

impl ShmHandler for App {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}
