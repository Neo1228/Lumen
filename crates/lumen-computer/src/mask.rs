//! Lumen's own windows are blanked in screenshots an agent takes: they show
//! approvals, other conversations and settings the agent was not asked to read.

/// A window on screen, in screen units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Listed {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    /// Belongs to Lumen.
    pub own: bool,
    /// Hides what lies behind it.
    pub occludes: bool,
}

/// A rectangle of the screenshot, in its pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PixelRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// The fill of a masked area: a flat grey no interface is made of.
const FILL: [u8; 3] = [96, 96, 96];

pub(crate) fn is_own(pid: u32, app: &str) -> bool {
    pid == std::process::id() || is_own_app(app)
}

/// Whether an application name, file name or bundle id is Lumen's: the app,
/// its helper programs and other instances of it.
pub(crate) fn is_own_app(app: &str) -> bool {
    let name = app
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(app)
        .to_ascii_lowercase();
    let name = name.trim_end_matches(".app").trim_end_matches(".exe");
    name.split(|c: char| !c.is_alphanumeric()).next() == Some("lumen") || name.ends_with(".lumen")
}

/// `(left, top, right, bottom)`.
type Edges = (f64, f64, f64, f64);

fn edges(window: &Listed) -> Edges {
    (
        window.x,
        window.y,
        window.x + window.width,
        window.y + window.height,
    )
}

/// What remains of `part` outside `cover`.
fn subtract(part: Edges, cover: Edges, out: &mut Vec<Edges>) {
    let (left, top, right, bottom) = part;
    let (a, b, c, d) = cover;
    if a >= right || c <= left || b >= bottom || d <= top {
        out.push(part);
        return;
    }
    if b > top {
        out.push((left, top, right, b));
    }
    if d < bottom {
        out.push((left, d, right, bottom));
    }
    if a > left {
        out.push((left, top.max(b), a, bottom.min(d)));
    }
    if c < right {
        out.push((c, top.max(b), right, bottom.min(d)));
    }
}

/// The parts of Lumen's windows that show, given `windows` front to back.
fn showing(windows: &[Listed]) -> Vec<Edges> {
    let mut out = Vec::new();
    for (index, window) in windows.iter().enumerate().filter(|(_, w)| w.own) {
        let mut parts = vec![edges(window)];
        for front in windows[..index].iter().filter(|w| !w.own && w.occludes) {
            let mut rest = Vec::with_capacity(parts.len());
            for part in parts {
                subtract(part, edges(front), &mut rest);
            }
            parts = rest;
        }
        out.append(&mut parts);
    }
    out
}

/// The areas to blank in a `width` x `height` screenshot whose pixel `(0, 0)` is
/// the screen point `origin` and whose pixels are `scale` screen units wide.
pub(crate) fn areas(
    windows: &[Listed],
    origin: (f64, f64),
    scale: (f64, f64),
    (width, height): (u32, u32),
) -> Vec<PixelRect> {
    // Rounded outwards: a sliver left at an edge can still be read.
    let clamp = |value: f64, limit: u32| value.clamp(0.0, f64::from(limit)) as u32;
    showing(windows)
        .into_iter()
        .filter_map(|(left, top, right, bottom)| {
            let x = clamp(((left - origin.0) / scale.0).floor(), width);
            let y = clamp(((top - origin.1) / scale.1).floor(), height);
            let right = clamp(((right - origin.0) / scale.0).ceil(), width);
            let bottom = clamp(((bottom - origin.1) / scale.1).ceil(), height);
            (right > x && bottom > y).then(|| PixelRect {
                x,
                y,
                width: right - x,
                height: bottom - y,
            })
        })
        .collect()
}

/// Blank `areas` of an 8-bit RGB image `width` pixels wide.
pub(crate) fn paint(rgb: &mut [u8], width: u32, areas: &[PixelRect]) {
    let stride = width as usize * 3;
    for area in areas {
        for row in area.y..area.y + area.height {
            let start = row as usize * stride + area.x as usize * 3;
            let Some(span) = rgb.get_mut(start..start + area.width as usize * 3) else {
                continue;
            };
            for pixel in span.as_chunks_mut::<3>().0 {
                *pixel = FILL;
            }
        }
    }
}

/// The on-screen windows of a macOS window list written as an XML property list,
/// front to back. `None` when it cannot be read.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn from_window_list(xml: &str) -> Option<Vec<Listed>> {
    use roxmltree::{Document, Node, ParsingOptions};

    fn entry<'a, 'input>(dict: Node<'a, 'input>, name: &str) -> Option<Node<'a, 'input>> {
        let mut children = dict.children().filter(Node::is_element);
        while let Some(key) = children.next() {
            let value = children.next()?;
            if key.text() == Some(name) {
                return Some(value);
            }
        }
        None
    }
    let number =
        |dict: Node<'_, '_>, name: &str| -> Option<f64> { entry(dict, name)?.text()?.parse().ok() };
    let options = ParsingOptions {
        allow_dtd: true,
        ..ParsingOptions::default()
    };
    let document = Document::parse_with_options(xml, options).ok()?;
    let list = document.root_element().first_element_child()?;
    Some(
        list.children()
            .filter(Node::is_element)
            .filter_map(|window| {
                let bounds = entry(window, "kCGWindowBounds")?;
                let pid = number(window, "kCGWindowOwnerPID")? as u32;
                let app = entry(window, "kCGWindowOwnerName")
                    .and_then(|node| node.text())
                    .unwrap_or_default();
                if number(window, "kCGWindowAlpha") == Some(0.0) {
                    return None;
                }
                // Ordinary windows and pop-up menus hide what is behind them. The
                // Dock and other system layers own see-through screen-sized windows.
                let layer = number(window, "kCGWindowLayer")? as i64;
                Some(Listed {
                    x: number(bounds, "X")?,
                    y: number(bounds, "Y")?,
                    width: number(bounds, "Width")?,
                    height: number(bounds, "Height")?,
                    own: is_own(pid, app),
                    occludes: matches!(layer, 0 | 101),
                })
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(x: f64, y: f64, width: f64, height: f64, own: bool) -> Listed {
        Listed {
            x,
            y,
            width,
            height,
            own,
            occludes: true,
        }
    }

    #[test]
    fn only_the_showing_parts_of_lumen_are_blanked_pixel_for_pixel() {
        // A 40x20 screen at half size: Lumen on the right, another window over
        // its lower left corner.
        let windows = [
            window(16.0, 10.0, 12.0, 10.0, false),
            window(20.0, 0.0, 20.0, 20.0, true),
        ];
        let areas = areas(&windows, (0.0, 0.0), (2.0, 2.0), (20, 10));
        let mut rgb = vec![255u8; 20 * 10 * 3];
        paint(&mut rgb, 20, &areas);
        for y in 0..10 {
            for x in 0..20 {
                let lumen = x >= 10 && !(x < 14 && y >= 5);
                let pixel = &rgb[(y * 20 + x) * 3..][..3];
                let expected: &[u8] = if lumen { &FILL } else { &[255, 255, 255] };
                assert_eq!(pixel, expected, "pixel {x},{y}");
            }
        }
    }

    #[test]
    fn the_window_list_is_read_front_to_back() {
        let entry = |app: &str, layer: i32, x: i32| {
            format!(
                "<dict><key>kCGWindowAlpha</key><real>1</real>\
                 <key>kCGWindowBounds</key><dict><key>Height</key><integer>10</integer>\
                 <key>Width</key><integer>10</integer><key>X</key><integer>{x}</integer>\
                 <key>Y</key><integer>0</integer></dict>\
                 <key>kCGWindowLayer</key><integer>{layer}</integer>\
                 <key>kCGWindowOwnerName</key><string>{app}</string>\
                 <key>kCGWindowOwnerPID</key><integer>1</integer></dict>"
            )
        };
        let xml = format!(
            "<?xml version=\"1.0\"?><!DOCTYPE plist PUBLIC \"a\" \"b\">\
             <plist version=\"1.0\"><array>{}{}</array></plist>",
            entry("Dock", 20, 0),
            entry("Lumen", 0, 5)
        );
        let windows = from_window_list(&xml).unwrap();
        assert_eq!(windows.len(), 2);
        assert!(!windows[0].occludes && !windows[0].own);
        assert!(windows[1].own && windows[1].x == 5.0);
        assert_eq!(showing(&windows), vec![(5.0, 0.0, 15.0, 10.0)]);
    }
}
