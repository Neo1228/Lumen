File: apps/lumen/src/view/image_lightbox.rs

In `image_lightbox_overlay`, on the picture built for `Some(image)` add a media stage crossfade keyed
by the displayed item (`media-stage-crossfade`: 120 ms ease-out from opacity 0.28, ANI-02):

```rust
        Some(image) => El::image(image)
            .key("lightbox.image")
            .enter(crate::view::widgets::enter::media_stage(&format!(
                "lightbox.image.{}.{}",
                view.name, view.position.0
            )))
```

(keep the existing `.role`, `.label`, `.size`, `.radius` chain after it).

File: apps/lumen/src/view/inspector/viewer.rs

1. Change `fn viewer_image_body(state: &State, png: &[u8], width: f32, body_h: f32)`
   to take the path (`path: &str`) and pass the path from `viewer_body_inner` where it calls
   `viewer_image_body` (`&viewer.path`).
2. On the `El::image(image)` with key `"viewer.image.bitmap"` add:
   `.enter(crate::view::widgets::enter::media_stage(&format!("viewer.image.bitmap.{path}.{}", frame)))`
   (and the same helper on the `viewer.svg.bitmap` image keyed with the svg path).

Why: image swaps have no crossfade; helper `media_stage` is in Motion-owned
`view/widgets/enter.rs` and verified time-stepped.
