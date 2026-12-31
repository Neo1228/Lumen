use crate::window::WindowState;
use crate::window::gpu::{self, LostSurface, recovery_after_lost};
use crate::window::pointer::cursor_kind_for;
use crate::window::resize::window_debug;
use crate::{AppSpec, CursorKind, RunError, WindowCommand};
use lumen_render::Renderer;
use lumen_ui::{Env, MAX_UI_ZOOM, MIN_UI_ZOOM, Runtime};
use std::sync::Arc;
use std::time::Instant;
use wgpu::TextureViewDescriptor;
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::ModifiersState;
use winit::window::Window;

impl<S: 'static> WindowState<S> {
    pub(super) fn new(
        window: Arc<Window>,
        accessibility_adapter: accesskit_winit::Adapter,
        event_loop: &ActiveEventLoop,
        spec: &AppSpec<S>,
        scene: Option<&str>,
        mut vibrancy: super::vibrancy::Vibrancy,
    ) -> Result<Self, RunError> {
        let size = window.inner_size();
        let width = size.width.max(1);
        let height = size.height.max(1);
        let scale = normalize_scale(window.scale_factor() as f32);

        let super::vibrancy_gpu::Opened {
            instance,
            surface,
            gpu:
                gpu::Gpu {
                    device,
                    queue,
                    config,
                    shaped,
                    alpha,
                    lost: device_lost,
                },
        } = super::vibrancy_gpu::open(
            event_loop.owned_display_handle(),
            &window,
            (width, height),
            crate::window::shape_wanted(spec),
            vibrancy.transparent_requested(),
        )?;
        vibrancy.set_alpha_surface(alpha);
        let renderer = Renderer::new(&device, &queue, config.format)?;

        let runtime = initial_runtime(spec, scene, (width, height), scale)?;

        Ok(Self {
            instance,
            device,
            queue,
            surface,
            config,
            renderer,
            runtime,
            adapter: accessibility_adapter,
            a11y: Default::default(),
            a11y_last: None,
            cursor: (0.0, 0.0),
            last_frame: Instant::now(),
            modifiers: ModifiersState::default(),
            hold_key_down: false,
            on_key: spec.on_key,
            on_scroll: spec.on_scroll,
            on_scroll_at: spec.on_scroll_at,
            on_tick: spec.on_tick,
            busy: spec.busy,
            idle_poll: spec.idle_poll,
            theme_dark: spec.theme_dark,
            reduce_motion: spec.reduce_motion,
            ui_zoom: spec.ui_zoom,
            zoom: 1.0,
            wants_raw_tab: spec.wants_raw_tab,
            wants_raw_ctrl: spec.wants_raw_ctrl,
            wants_raw_escape: spec.wants_raw_escape,
            wants_text_input: spec.wants_text_input,
            on_chord: spec.on_chord,
            on_raw_chord: spec.on_raw_chord,
            focus_request: spec.focus_request,
            focus_read: spec.focus_read,
            announce: spec.announce,
            ime_cursor_area: spec.ime_cursor_area,
            wants_ime: spec.wants_ime,
            ime_allowed: super::ime::INITIAL_IME_ALLOWED,
            wake_at: None,
            wake_due: None,
            scale_factor: scale,
            occluded: false,
            window_focused: true,
            on_resize: spec.on_resize,
            on_hover: spec.on_hover,
            on_pointer_move: spec.on_pointer_move,
            on_pointer_move_changed: spec.on_pointer_move_changed,
            on_pointer_down: spec.on_pointer_down,
            on_pointer_down_ext: spec.on_pointer_down_ext,
            on_pointer_middle: spec.on_pointer_middle,
            press_clicks: Default::default(),
            on_pointer_up: spec.on_pointer_up,
            on_pinch: spec.on_pinch,
            on_context: spec.on_context,
            on_keyboard_context: spec.on_keyboard_context,
            queued_key: spec.queued_key,
            on_file_drop: spec.on_file_drop,
            on_file_drop_at: spec.on_file_drop_at,
            on_file_hover: spec.on_file_hover,
            on_focus_change: spec.on_focus_change,
            on_window_focus: spec.on_window_focus,
            last_focus_sent: None,
            last_ime_area: None,
            preedit_active: false,
            first_key: super::first_key::FirstKey::new(),
            zero_sized: false,
            pending_resize: Default::default(),
            shaped,
            vibrancy,
            device_lost,
            lost_in_a_row: 0,
            window_radius: spec.window_radius,
            window_outline: spec.window_outline,
            header_clicks: Default::default(),
            window_command: spec.window_command,
            dock_badge: spec.dock_badge,
            badge_shown: 0,
            title: spec.title,
            left_down: false,
            press_origin: None,
            drag_exceeded: false,
            last_hover: None,
            cursor_kind: CursorKind::Default,
            edge_resize: None,
            cursor_stale: false,
            close_requested: false,
            on_close_request: spec.on_close_request,
            force_render: true,
            gate: Default::default(),
            probe: super::probe::Probe::from_env(),
            chrome: super::menu::Chrome::new(spec),
            scaled_scene: None,
            window,
        })
    }

    pub(super) fn scale(&self) -> f32 {
        normalize_scale(self.scale_factor)
    }

    /// `scale_factor` is the OS display scale; the stored one also carries the UI zoom.
    fn update_scale_factor(&mut self, scale_factor: f32) {
        let old_scale = self.scale();
        let scale = normalize_scale(normalize_scale(scale_factor) * self.zoom);
        self.scale_factor = scale;
        // The pointer does not move when the window changes monitors; keep its
        // physical position fixed and convert the cached logical point.
        (self.cursor, self.press_origin) =
            rescale_pointer_anchors(self.cursor, self.press_origin, old_scale, scale);
    }

    /// Record a `Resized` event; the redraw applies the newest size once.
    /// A zero-sized (minimised) report is applied at once: the redraw must not
    /// run against a surface the window no longer has.
    pub(super) fn queue_resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            self.pending_resize.clear();
            self.resize(width, height);
        } else if self.pending_resize.push(width, height) {
            self.window.request_redraw();
        }
    }

    pub(super) fn resize(&mut self, width: u32, height: u32) {
        let scale = normalize_scale(self.window.scale_factor() as f32);
        self.update_scale_factor(scale);
        self.apply_size(width, height, self.scale());
    }

    /// Follow the app's UI zoom: a changed factor rescales the surface and the layout.
    fn sync_zoom(&mut self) {
        let Some(ui_zoom) = self.ui_zoom else {
            return;
        };
        let wanted = ui_zoom(self.runtime.state());
        let wanted = if wanted.is_finite() {
            wanted.clamp(MIN_UI_ZOOM, MAX_UI_ZOOM)
        } else {
            1.0
        };
        if (wanted - self.zoom).abs() < 1e-3 {
            return;
        }
        self.zoom = wanted;
        self.update_scale_factor(self.window.scale_factor() as f32);
        let size = self.window.inner_size();
        let scale = self.scale();
        self.apply_size(size.width, size.height, scale);
        self.force_render = true;
        self.window.request_redraw();
    }

    fn apply_size(&mut self, width: u32, height: u32, scale: f32) {
        let plan = plan_resize(
            (self.config.width, self.config.height),
            self.runtime.size(),
            self.runtime.env().scale,
            (width, height),
            scale,
            self.device.limits().max_texture_dimension_2d,
            self.zero_sized,
        );
        let Some(plan) = plan else {
            // Minimised (zero-sized) windows keep the last surface; remember
            // it so the restore redraws even though the size is unchanged.
            self.zero_sized = true;
            return;
        };
        self.zero_sized = false;
        if plan.reconfigure {
            self.config.width = plan.surface.0;
            self.config.height = plan.surface.1;
            self.surface.configure(&self.device, &self.config);
        }
        if plan.size_changed {
            self.runtime.resize(plan.logical.0, plan.logical.1);
        }
        if plan.scale_changed {
            self.runtime.set_scale(plan.scale);
        }
        if (plan.size_changed || plan.scale_changed)
            && let Some(on_resize) = self.on_resize
        {
            on_resize(
                self.runtime.state_mut_clean(),
                plan.logical.0,
                plan.logical.1,
            );
            self.runtime.mark_dirty();
        }
        if plan.force_render {
            self.force_render = true;
        }
        if plan.redraw {
            self.window.request_redraw();
        }
    }

    pub(super) fn scale_factor_changed(&mut self, scale_factor: f64) {
        self.update_scale_factor(scale_factor as f32);
        let scale = self.scale();
        let size = self.window.inner_size();
        self.apply_size(size.width, size.height, scale);
    }

    fn sync_theme(&mut self) {
        // Overlay scrollbars fade out when idle on macOS; elsewhere thumbs stay visible.
        self.runtime
            .set_scrollbar_autohide(cfg!(target_os = "macos"));
        if let Some(theme_dark) = self.theme_dark {
            let dark = theme_dark(self.runtime.state());
            if self.runtime.theme().dark != dark {
                self.runtime.set_theme(dark);
            }
        }
        if let Some(reduce_motion) = self.reduce_motion {
            let reduced = reduce_motion(self.runtime.state());
            self.runtime.set_reduce_motion(reduced);
        }
    }

    /// Close unless the app vetoes; a veto repaints so its prompt shows.
    pub(super) fn request_close(&mut self) {
        let Some(on_close_request) = self.on_close_request else {
            self.close_requested = true;
            return;
        };
        if on_close_request(self.runtime.state_mut_clean()) {
            self.close_requested = true;
        } else {
            self.runtime.mark_dirty();
            self.window.request_redraw();
        }
    }

    /// Put the app's count on the Dock icon when it changed.
    fn apply_dock_badge(&mut self) {
        let count = self
            .dock_badge
            .map_or(0, |count| count(self.runtime.state()));
        if count == self.badge_shown {
            return;
        }
        self.badge_shown = count;
        #[cfg(target_os = "macos")]
        if let Some(main_thread) = objc2::MainThreadMarker::new() {
            let label =
                (count > 0).then(|| objc2_foundation::NSString::from_str(&count.to_string()));
            objc2_app_kit::NSApplication::sharedApplication(main_thread)
                .dockTile()
                .setBadgeLabel(label.as_deref());
        }
    }

    pub(super) fn apply_window_commands(&mut self) {
        self.apply_dock_badge();
        let Some(window_command) = self.window_command else {
            return;
        };
        // Bounded so a callback that fails to consume its queued command
        // cannot spin the event loop forever.
        for _ in 0..16 {
            let Some(command) = window_command(self.runtime.state_mut_clean()) else {
                break;
            };
            match command {
                WindowCommand::Minimize => self.window.set_minimized(true),
                WindowCommand::ToggleMaximize => {
                    self.window.set_maximized(!self.window.is_maximized());
                }
                WindowCommand::ToggleFullscreen => {
                    let next = if self.window.fullscreen().is_some() {
                        None
                    } else {
                        Some(winit::window::Fullscreen::Borderless(None))
                    };
                    self.window.set_fullscreen(next);
                }
                WindowCommand::Close => {
                    self.request_close();
                    break;
                }
                WindowCommand::Drag => {
                    let _ = self.window.drag_window();
                }
                WindowCommand::Raise => {
                    self.window.set_minimized(false);
                    self.window.focus_window();
                }
            }
        }
    }

    pub(super) fn is_busy(&self) -> bool {
        self.busy.is_some_and(|busy| busy(self.runtime.state()))
    }

    pub(super) fn redraw(&mut self) -> Result<(), RunError> {
        if let Some(probe) = &mut self.probe {
            probe.start();
            self.runtime.mark_commits();
        }
        let (scene_changed, busy_now) = self.advance_frame();
        if let Some(probe) = &mut self.probe {
            probe.marks.advanced = Instant::now();
        }
        if !scene_changed && !self.force_render {
            self.probe_unchanged();
            self.schedule_next(busy_now);
            return Ok(());
        }
        let hash = self.runtime.render_hash();
        if !self.gate.should_draw(hash, self.force_render) {
            self.probe_unchanged();
            if window_debug() {
                eprintln!(
                    "window redraw skipped: unchanged ({} so far)",
                    self.gate.skipped()
                );
            }
            self.schedule_next(busy_now);
            return Ok(());
        }
        self.force_render = false;

        let scale = self.scale();
        self.refresh_scaled_scene(scale);
        if self.scaled_scene.is_none() {
            return Ok(());
        }
        let debug = window_debug();
        if debug && let Some((_, _, scene)) = self.scaled_scene.as_ref() {
            eprintln!(
                "window redraw: scale={scale} config={}x{} rects={} texts={}",
                self.config.width,
                self.config.height,
                scene.rects.len(),
                scene.texts.len()
            );
        }
        self.renderer.set_window_shape(window_shape_for(
            self.shaped,
            self.window_radius,
            self.window_outline,
            scale,
            self.window.fullscreen().is_some(),
        ));
        if self.device_lost() {
            return self.recover_gpu();
        }
        if let Some(probe) = &mut self.probe {
            probe.marks.acquiring = Instant::now();
            self.renderer.mark_submits();
        }
        let Some(frame) = self.acquire_frame(debug, busy_now)? else {
            if let Some(probe) = &mut self.probe {
                probe.missed();
            }
            return Ok(());
        };
        if let Some(probe) = &mut self.probe {
            probe.marks.acquired = Instant::now();
        }
        let Some((_, _, scene)) = self.scaled_scene.as_ref() else {
            return Ok(());
        };
        let view = frame.texture.create_view(&TextureViewDescriptor::default());
        self.renderer.render_scene(
            &self.device,
            &self.queue,
            scene,
            &view,
            self.config.width,
            self.config.height,
        )?;
        if let Some(probe) = &mut self.probe {
            probe.marks.rendered = Instant::now();
            probe.marks.encoded = self.renderer.encoded_at().unwrap_or(probe.marks.rendered);
        }
        self.queue.present(frame);
        self.record_presented(scale);
        self.gate.presented(hash);
        if debug {
            eprintln!("window surface: presented");
        }
        self.schedule_next(busy_now);
        Ok(())
    }

    /// Tell the instrument this redraw shows nothing new.
    fn probe_unchanged(&mut self) {
        if let Some(probe) = &mut self.probe {
            probe.unchanged(self.runtime.is_dirty());
        }
    }

    /// Hand the instrument the frame that was just presented.
    fn record_presented(&mut self, scale: f32) {
        let Some(probe) = &mut self.probe else {
            return;
        };
        probe.presented();
        let (device, config) = (&self.device, &self.config);
        probe.describe(|| {
            let adapter = device.adapter_info();
            format!(
                "{} ({:?}), {}x{} px at scale {scale}, {:?}, frame latency {}",
                adapter.name,
                adapter.backend,
                config.width,
                config.height,
                config.present_mode,
                config.desired_maximum_frame_latency
            )
        });
    }

    /// Everything a frame does before drawing: pending resize, tick, runtime
    /// frame, focus/theme/IME/hover/cursor sync. Returns `(scene_changed, busy)`.
    fn advance_frame(&mut self) -> (bool, bool) {
        if let Some((width, height)) = self.pending_resize.take() {
            self.resize(width, height);
        }
        // This frame reads whatever was queued so far; output from here on raises a new wake.
        self.wake_due = None;
        super::WOKEN.lower();
        let now = Instant::now();
        // Real elapsed time: the runtime keeps its caret and animation clocks honest across idle
        // wakes and bounds the spring step itself (`MOTION_STEP_MAX`).
        let dt = now.duration_since(self.last_frame).as_secs_f32();
        self.last_frame = now;
        if let Some(on_tick) = self.on_tick
            && on_tick(self.runtime.state_mut_clean())
        {
            self.runtime.mark_dirty();
        }
        self.apply_focus_request();
        self.drain_announcements();
        self.sync_focus_callback();
        self.sync_theme();
        self.sync_glass();
        self.sync_zoom();
        let scene_changed = self.runtime.frame(dt);
        if let Some(probe) = &mut self.probe {
            probe.built(self.runtime.committed_at());
        }
        self.sync_focus_callback();
        if let Some(read) = self.focus_read {
            let focused = self.runtime.focused_key().map(str::to_owned);
            read(self.runtime.state_mut_clean(), focused.as_deref());
        }
        // After the frame: a closed menu has given focus back to the field.
        if let Some(key) = self
            .queued_key
            .and_then(|queued| queued(self.runtime.state_mut_clean()))
        {
            if key == lumen_input::KeyInput::Paste {
                self.paste_clipboard();
            } else {
                self.deliver_key(key);
            }
        }
        if self.runtime.is_dirty() {
            self.window.request_redraw();
        }
        self.sync_ime_area();
        self.sync_hover();
        if let Some((px, py)) = self.runtime.pointer_position() {
            let kind = self
                .runtime
                .hit_at(px, py)
                .map(|hit| cursor_kind_for(hit.key.as_deref(), hit.role.as_deref(), hit.press))
                .unwrap_or(CursorKind::Default);
            self.apply_cursor(kind);
        }
        let busy_now = self.is_busy();
        self.apply_window_commands();
        self.sync_accessibility(false);
        (scene_changed, busy_now)
    }

    /// Re-project the runtime scene for `scale` when the revision or scale changed.
    fn refresh_scaled_scene(&mut self, scale: f32) {
        let revision = self.runtime.scene_revision();
        let needs_scale = match &self.scaled_scene {
            Some((cached_revision, cached_scale, _)) => {
                *cached_revision != revision || (*cached_scale - scale).abs() > f32::EPSILON
            }
            None => true,
        };
        if !needs_scale {
            return;
        }
        let source = self.runtime.scene();
        if let Some((cached_revision, cached_scale, cached)) = self.scaled_scene.as_mut() {
            *cached_revision = revision;
            *cached_scale = scale;
            source.scaled_for_render_into(scale, cached);
        } else {
            self.scaled_scene = Some((revision, scale, source.scaled_for_render(scale)));
        }
    }

    /// The next swapchain frame, or `None` when this redraw must be retried
    /// (surface reconfigured, occluded, timed out, lost and recovered).
    fn acquire_frame(
        &mut self,
        debug: bool,
        busy_now: bool,
    ) -> Result<Option<wgpu::SurfaceTexture>, RunError> {
        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) => {
                self.occluded = false;
                self.lost_in_a_row = 0;
                frame
            }
            wgpu::CurrentSurfaceTexture::Suboptimal(_) | wgpu::CurrentSurfaceTexture::Outdated => {
                if debug {
                    eprintln!("window surface: suboptimal/outdated");
                }
                self.surface.configure(&self.device, &self.config);
                self.force_render = true;
                self.window.request_redraw();
                return Ok(None);
            }
            wgpu::CurrentSurfaceTexture::Timeout => {
                if debug {
                    eprintln!("window surface: timeout");
                }
                self.force_render = true;
                self.schedule_active_poll();
                return Ok(None);
            }
            wgpu::CurrentSurfaceTexture::Occluded => {
                if debug {
                    eprintln!("window surface: occluded");
                }
                self.occluded = true;
                self.force_render = true;
                if busy_now {
                    self.schedule_active_poll();
                } else {
                    self.schedule_idle_poll();
                }
                return Ok(None);
            }
            wgpu::CurrentSurfaceTexture::Lost => {
                if debug {
                    eprintln!("window surface: lost");
                }
                self.lost_in_a_row += 1;
                match recovery_after_lost(self.lost_in_a_row) {
                    LostSurface::RecreateSurface => {
                        self.surface = self.instance.create_surface(Arc::clone(&self.window))?;
                        self.surface.configure(&self.device, &self.config);
                        self.force_render = true;
                        self.window.request_redraw();
                    }
                    LostSurface::RecreateDevice => self.recover_gpu()?,
                }
                return Ok(None);
            }
            wgpu::CurrentSurfaceTexture::Validation => {
                return Err(RunError::SurfaceValidation);
            }
        };
        Ok(Some(frame))
    }

    /// Ask for the next wake-up: animation frame, active poll or idle poll.
    fn schedule_next(&mut self, busy_now: bool) {
        if self.runtime.animating() {
            self.request_animation_frame();
        } else if busy_now {
            self.schedule_active_poll();
        } else {
            self.schedule_idle_poll();
        }
    }
}

/// The runtime for a window of `physical` px at `scale`: app state, the named
/// scene, the first `on_resize`, theme and one frame.
fn initial_runtime<S: 'static>(
    spec: &AppSpec<S>,
    scene: Option<&str>,
    physical: (u32, u32),
    scale: f32,
) -> Result<Runtime<S>, RunError> {
    let env = Env {
        system_dark: true,
        scale,
    };
    let (logical_width, logical_height) = (physical.0 as f32 / scale, physical.1 as f32 / scale);
    let mut runtime = Runtime::new(
        (spec.state)(),
        spec.view,
        (logical_width, logical_height),
        env,
    );
    if let Some(name) = scene {
        let modifier = spec
            .scenes
            .iter()
            .find(|(scene_name, _)| *scene_name == name)
            .ok_or_else(|| RunError::UnknownScene(name.to_owned()))?;
        modifier.1(runtime.state_mut());
    }
    if let Some(on_resize) = spec.on_resize {
        on_resize(runtime.state_mut_clean(), logical_width, logical_height);
        runtime.mark_dirty();
    }
    crate::headless::sync_theme(spec, &mut runtime);
    runtime.frame(0.0);
    Ok(runtime)
}

/// What a resize / scale-factor event requires of the surface and runtime.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct ResizePlan {
    /// Surface size in physical px after the GPU limit clamp.
    pub(super) surface: (u32, u32),
    pub(super) scale: f32,
    /// Logical size handed to the runtime.
    pub(super) logical: (f32, f32),
    /// The swapchain must be (re)configured.
    pub(super) reconfigure: bool,
    pub(super) size_changed: bool,
    pub(super) scale_changed: bool,
    pub(super) force_render: bool,
    pub(super) redraw: bool,
}

/// Decide how to apply a new physical size and scale. `None` means the size
/// is degenerate (minimised window: zero width/height); the caller keeps the
/// old surface. `was_zero` marks the first valid size after such a gap: the
/// swapchain is reconfigured and a frame is forced even though the size looks
/// unchanged, because no redraw is otherwise requested on restore.
pub(super) fn plan_resize(
    config: (u32, u32),
    runtime_size: (f32, f32),
    runtime_scale: f32,
    new: (u32, u32),
    scale: f32,
    max_dimension: u32,
    was_zero: bool,
) -> Option<ResizePlan> {
    let surface = clamp_surface_size(new.0, new.1, max_dimension)?;
    let scale = normalize_scale(scale);
    let logical = (surface.0 as f32 / scale, surface.1 as f32 / scale);
    let surface_changed = config != surface;
    let size_changed = runtime_size != logical;
    let scale_changed = (runtime_scale - scale).abs() > f32::EPSILON;
    Some(ResizePlan {
        surface,
        scale,
        logical,
        reconfigure: surface_changed || was_zero,
        size_changed,
        scale_changed,
        force_render: size_changed || scale_changed || was_zero,
        redraw: surface_changed || size_changed || scale_changed || was_zero,
    })
}

/// Rescale every cached logical point when the scale factor changes so a drag
/// in progress keeps its physical anchor (the pointer did not move).
pub(super) fn rescale_pointer_anchors(
    cursor: (f32, f32),
    press_origin: Option<(f32, f32)>,
    old_scale: f32,
    new_scale: f32,
) -> ((f32, f32), Option<(f32, f32)>) {
    (
        rescale_logical_cursor(cursor, old_scale, new_scale),
        press_origin.map(|origin| rescale_logical_cursor(origin, old_scale, new_scale)),
    )
}

/// Renderer window shape for the current window state: none when not shaped
/// or in fullscreen (square), otherwise radius and 1 logical px outline
/// scaled to physical px.
pub(super) fn window_shape_for(
    shaped: bool,
    radius: f32,
    outline: Option<lumen_ui::Color>,
    scale: f32,
    fullscreen: bool,
) -> Option<lumen_render::WindowShape> {
    if !shaped || fullscreen || !radius.is_finite() || radius <= 0.0 {
        return None;
    }
    let scale = normalize_scale(scale);
    Some(lumen_render::WindowShape {
        radius: radius * scale,
        outline,
        outline_width: scale,
    })
}

pub(super) fn normalize_scale(scale: f32) -> f32 {
    if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    }
}

pub(super) fn rescale_logical_cursor(
    cursor: (f32, f32),
    old_scale: f32,
    new_scale: f32,
) -> (f32, f32) {
    let old_scale = normalize_scale(old_scale);
    let new_scale = normalize_scale(new_scale);
    if (new_scale - old_scale).abs() <= f32::EPSILON {
        return cursor;
    }
    (
        cursor.0 * old_scale / new_scale,
        cursor.1 * old_scale / new_scale,
    )
}

/// Clamp a physical surface size to the GPU texture limit and keep it non-zero.
pub(super) fn clamp_surface_size(
    width: u32,
    height: u32,
    max_dimension: u32,
) -> Option<(u32, u32)> {
    if width == 0 || height == 0 || max_dimension == 0 {
        return None;
    }
    Some((width.min(max_dimension), height.min(max_dimension)))
}
