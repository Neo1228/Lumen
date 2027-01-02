use std::time::Instant;

use glyphon::{
    Attrs, Buffer, Color as TextColor, Metrics, Resolution, Shaping, Style, TextArea, Weight,
};
use lumen_input::spans::{self, Count, Span};

use crate::error::{RenderError, Result};
use crate::fonts::font_system;
use crate::instances::{
    INSTANCE_FLOATS, backdrop_hash, push_instance, push_rect, upload_instances,
};
use crate::renderer::Renderer;
use crate::renderer::passes::FrameLayout;
use crate::text::{
    CachedText, PreparedArea, collect_text_areas, ink_offset, safe_font_size, shape_box, text_key,
};
use lumen_ui::{Color, Scene};
use wgpu::{CommandEncoderDescriptor, Device, Queue, TextureView};

impl Renderer {
    /// Draw `scene` into `view` (`width` x `height` device pixels): backdrop passes
    /// when the backdrop rects changed, then the layers in ascending order and the
    /// window-shape pass. A zero-sized target draws nothing.
    pub fn render_scene(
        &mut self,
        device: &Device,
        queue: &Queue,
        scene: &Scene,
        view: &TextureView,
        width: u32,
        height: u32,
    ) -> Result<()> {
        if width == 0 || height == 0 {
            return Ok(());
        }
        let max = device.limits().max_texture_dimension_2d;
        if width > max || height > max {
            return Err(RenderError::InvalidSize { width, height, max });
        }
        let radius = self.window_shape.map_or(0.0, |shape| shape.radius);
        let globals = [width as f32, height as f32, radius, 0.0_f32];
        queue.write_buffer(&self.globals, 0, bytemuck::cast_slice(&globals));

        self.collect_layers(scene);
        self.prepare_icons(device, queue, scene);
        let layout = self.prepare_instances(device, queue, scene, width, height);
        self.prepare_text(device, queue, scene, width, height)?;

        // Offscreen backdrop/blur targets only exist when a frame paints glass or a
        // backdrop: a plain scene binds the dummy texture that is already there, so
        // resizes and snapshots allocate no full-size textures or bind groups.
        let targets = if layout.uses_targets {
            Some(self.take_targets(device, width, height)?)
        } else {
            None
        };
        let main_bind_group = targets
            .as_ref()
            .map_or(&self.bg_bind_group, |targets| &targets.main_bind_group);

        let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor {
            label: Some("lumen frame encoder"),
        });
        if layout.backdrop_changed
            && let Some(targets) = targets.as_ref()
        {
            self.encode_backdrop_passes(&mut encoder, targets, layout.bg_count);
        }
        self.encode_layer_pass(&mut encoder, main_bind_group, view)?;
        self.encode_shape_pass(&mut encoder, main_bind_group, view, &layout);
        let commands = encoder.finish();
        if let Some(encoded) = &mut self.encoded_at {
            *encoded = Instant::now();
        }
        queue.submit(Some(commands));
        if let Some(targets) = targets {
            self.targets = Some(targets);
        }
        if layout.backdrop_changed {
            self.backdrop_hash = Some(layout.backdrop_hash);
        }
        self.atlas.trim();
        Ok(())
    }

    /// Fill the backdrop and main instance buffers; returns the draw ranges.
    fn prepare_instances(
        &mut self,
        device: &Device,
        queue: &Queue,
        scene: &Scene,
        width: u32,
        height: u32,
    ) -> FrameLayout {
        let backdrop_hash = backdrop_hash(scene, width, height);
        let backdrop_changed = self.backdrop_hash != Some(backdrop_hash);
        let uses_targets = scene.rects.iter().any(|rect| rect.backdrop || rect.glass);
        self.bg_instances.clear();
        self.main_instances.clear();
        self.main_instances
            .reserve((scene.rects.len() + 1) * INSTANCE_FLOATS);
        // Instance 0 paints the (blurred) backdrop layer over the whole frame, opaque; without
        // backdrop rects it is plain black. A translucent window keeps the clear transparent
        // unless the scene really has a backdrop.
        let has_backdrop = scene.rects.iter().any(|rect| rect.backdrop);
        if !self.translucent || has_backdrop {
            push_instance(
                &mut self.main_instances,
                0.0,
                0.0,
                width as f32,
                height as f32,
                Color::TRANSPARENT,
                Color::TRANSPARENT,
                [0.0; 4],
                0.0,
                false,
                true,
                [0.0, 0.0, width as f32, height as f32],
                ([0.0; 4], [0.0; 4]),
            );
        }
        if backdrop_changed {
            let backdrop_count = scene.rects.iter().filter(|rect| rect.backdrop).count();
            self.bg_instances.reserve(backdrop_count * INSTANCE_FLOATS);
        }
        for rect in &scene.rects {
            if rect.backdrop && backdrop_changed {
                push_rect(&mut self.bg_instances, rect, false);
            }
        }
        // Instance 0 (the backdrop) belongs to the base layer's range.
        let mut start = 0;
        for draw in &mut self.frame_layers {
            for rect in &scene.rects {
                if !rect.backdrop && rect.layer == draw.layer {
                    push_rect(&mut self.main_instances, rect, rect.glass);
                }
            }
            let end = (self.main_instances.len() / INSTANCE_FLOATS) as u32;
            draw.rects = start..end;
            start = end;
        }
        let outline = self.window_shape.and_then(|shape| {
            let color = shape.outline?;
            let index = start;
            let radius = shape.radius.min(width.min(height) as f32 * 0.5);
            push_instance(
                &mut self.main_instances,
                0.0,
                0.0,
                width as f32,
                height as f32,
                // Transparent fill in the ring's own colour keeps the inner
                // anti-aliased edge from darkening toward black.
                color.alpha(0),
                color,
                [radius; 4],
                shape.outline_width.max(0.0),
                false,
                false,
                [0.0, 0.0, width as f32, height as f32],
                ([0.0; 4], [0.0; 4]),
            );
            Some(index)
        });
        let bg_count = (self.bg_instances.len() / INSTANCE_FLOATS) as u32;
        if backdrop_changed {
            upload_instances(
                device,
                queue,
                &mut self.bg_buffer,
                &mut self.bg_capacity,
                &self.bg_instances,
                "lumen backdrop instances",
            );
        }
        upload_instances(
            device,
            queue,
            &mut self.main_buffer,
            &mut self.main_capacity,
            &self.main_instances,
            "lumen main instances",
        );
        FrameLayout {
            backdrop_changed,
            backdrop_hash,
            bg_count,
            outline,
            uses_targets,
        }
    }

    /// Shape new text (shared font system) and upload glyphs for every layer.
    fn prepare_text(
        &mut self,
        device: &Device,
        queue: &Queue,
        scene: &Scene,
        width: u32,
        height: u32,
    ) -> Result<()> {
        self.viewport.update(queue, Resolution { width, height });

        // The shared font lock is held only where cosmic-text needs `&mut FontSystem`
        // (shaping one text, preparing one layer's glyphs). Keys, cache lookups and
        // the area lists are built without it, so another thread measuring text
        // waits for one step, not the whole prepare.
        self.text_generation = self.text_generation.wrapping_add(1);
        let generation = self.text_generation;
        self.text_keys.clear();
        self.text_keys.reserve(scene.texts.len());
        self.text_misses.clear();
        for (index, text) in scene.texts.iter().enumerate() {
            let key = text_key(text);
            self.text_keys.push(key);
            match self.text_cache.get_mut(&key) {
                Some(cached) => cached.generation = generation,
                None => self.text_misses.push(index),
            }
        }
        for &index in &self.text_misses {
            let (text, key) = (&scene.texts[index], self.text_keys[index]);
            if let Some(cached) = self.text_cache.get_mut(&key) {
                // The same text twice in one frame: shaped by its first occurrence.
                cached.generation = generation;
                continue;
            }
            let _span = spans::span(Span::Shape);
            spans::count(Count::Shaped);
            let font_size = safe_font_size(text.size);
            let line_height = lumen_ui::scale::line_height(font_size).max(font_size);
            let family = text.family.as_deref().or_else(|| {
                (!text.mono)
                    .then(crate::fonts::ui_family_override)
                    .flatten()
            });
            let buffer = {
                let mut fonts = font_system();
                let attrs = Attrs::new()
                    .family(crate::fonts::family_for(&fonts, text.mono, family))
                    .weight(Weight(text.weight.value()))
                    .font_features(if text.no_ligatures {
                        crate::text::plain_features()
                    } else {
                        glyphon::cosmic_text::FontFeatures::new()
                    })
                    .style(if text.italic {
                        Style::Italic
                    } else {
                        Style::Normal
                    });
                let mut buffer = Buffer::new(&mut fonts, Metrics::new(font_size, line_height));
                shape_box(&mut buffer, text);
                buffer.set_text(&text.content, &attrs, Shaping::Advanced, None);
                buffer.shape_until_scroll(&mut fonts, false);
                buffer
            };
            self.text_cache
                .insert(key, CachedText { buffer, generation });
        }
        // Drop texts from earlier frames before glyph preparation: a frame that fails
        // (atlas full, device error) must not leave its shaped buffers in the cache.
        self.text_cache
            .retain(|_, cached| cached.generation == generation);
        self.grow_text_renderers(device);
        self.collect_prepared_areas(scene);
        // Spinners, pulses and the caret repaint frames whose text did not move: keep the glyph
        // vertices then. All layers or none, so an atlas trim can never evict a glyph that a
        // kept renderer still draws while another one is prepared.
        if self.prepared_size == Some((width, height)) && self.next_areas == self.prepared_areas {
            return Ok(());
        }
        // Unset until every layer is prepared, so a failed frame is prepared again.
        self.prepared_size = None;
        std::mem::swap(&mut self.prepared_areas, &mut self.next_areas);
        let Self {
            text_renderers,
            prepared_areas,
            frame_layers,
            atlas,
            viewport,
            swash_cache,
            text_cache,
            ..
        } = self;
        for (index, (draw, renderer)) in frame_layers.iter().zip(text_renderers).enumerate() {
            if !draw.has_text {
                continue;
            }
            let areas = prepared_areas
                .iter()
                .filter(|area| area.renderer == index)
                .filter_map(|area| {
                    Some(TextArea {
                        buffer: &text_cache.get(&area.key)?.buffer,
                        left: area.left,
                        top: area.top,
                        scale: 1.0,
                        bounds: area.bounds,
                        default_color: TextColor::rgba(
                            area.color.r,
                            area.color.g,
                            area.color.b,
                            area.color.a,
                        ),
                        custom_glyphs: &[],
                    })
                });
            let mut fonts = font_system();
            renderer.prepare(
                device,
                queue,
                &mut fonts,
                atlas,
                viewport,
                areas,
                swash_cache,
            )?;
        }
        self.prepared_size = Some((width, height));
        Ok(())
    }

    /// List what every layer's glyph renderer has to draw this frame into `next_areas`.
    fn collect_prepared_areas(&mut self, scene: &Scene) {
        let Self {
            text_areas,
            next_areas,
            frame_layers,
            text_keys,
            text_cache,
            ..
        } = self;
        next_areas.clear();
        for (renderer, draw) in frame_layers.iter_mut().enumerate() {
            collect_text_areas(scene, text_keys, text_cache, draw.layer, text_areas);
            draw.has_text = !text_areas.is_empty();
            next_areas.extend(text_areas.iter().filter_map(|spec| {
                let index = spec.text as usize;
                let text = scene.texts.get(index)?;
                let key = *text_keys.get(index)?;
                let (dx, dy) = ink_offset(text, &text_cache.get(&key)?.buffer);
                Some(PreparedArea {
                    renderer,
                    key,
                    left: text.rect.x + dx,
                    top: text.rect.y + dy,
                    bounds: spec.bounds,
                    color: text.color,
                })
            }));
        }
    }
}
