//! SVG path data (`d`) parser, including arcs.

use tiny_skia::PathBuilder;

use super::number::scan_number;

struct PathParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> PathParser<'a> {
    fn new(d: &'a str) -> Self {
        Self {
            bytes: d.as_bytes(),
            pos: 0,
        }
    }

    fn skip_sep(&mut self) {
        while self.pos < self.bytes.len()
            && (self.bytes[self.pos].is_ascii_whitespace() || self.bytes[self.pos] == b',')
        {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_sep();
        self.bytes.get(self.pos).copied()
    }

    fn take_command(&mut self) -> Option<u8> {
        let b = self.peek()?;
        if b.is_ascii_alphabetic() {
            self.pos += 1;
            Some(b)
        } else {
            None
        }
    }

    fn number(&mut self) -> Option<f32> {
        scan_number(self.bytes, &mut self.pos)
    }

    fn flag(&mut self) -> Option<bool> {
        self.skip_sep();
        match self.bytes.get(self.pos).copied()? {
            b'0' => {
                self.pos += 1;
                Some(false)
            }
            b'1' => {
                self.pos += 1;
                Some(true)
            }
            _ => None,
        }
    }
}

fn is_valid_command(c: u8) -> bool {
    matches!(
        c,
        b'M' | b'm'
            | b'L'
            | b'l'
            | b'H'
            | b'h'
            | b'V'
            | b'v'
            | b'C'
            | b'c'
            | b'S'
            | b's'
            | b'Q'
            | b'q'
            | b'T'
            | b't'
            | b'A'
            | b'a'
            | b'Z'
            | b'z'
    )
}

type Point = (f32, f32);

/// Pen state between commands.
#[derive(Default)]
struct PathState {
    cur: Point,
    sub_start: Point,
    /// Command repeated when numbers follow without a letter.
    prev_cmd: Option<u8>,
    /// Upper-case command that ran last (smooth curves look at it).
    last_cmd: Option<u8>,
    last_cubic_ctrl: Option<Point>,
    last_quad_ctrl: Option<Point>,
    need_move: bool,
    started: bool,
}

impl PathState {
    /// The command for the next segment: an explicit letter, else the repeated one.
    fn next_command(&self, p: &mut PathParser<'_>) -> Option<u8> {
        let cmd = match p.take_command() {
            Some(c) if is_valid_command(c) => c,
            Some(_) => return None,
            None => self.prev_cmd?,
        };
        (self.started || cmd.eq_ignore_ascii_case(&b'M')).then_some(cmd)
    }

    fn move_to(&mut self, builder: &mut PathBuilder, rel: bool, to: Point) {
        builder.move_to(to.0, to.1);
        self.cur = to;
        self.sub_start = to;
        self.started = true;
        self.need_move = false;
        self.prev_cmd = Some(if rel { b'l' } else { b'L' });
        self.last_cmd = Some(b'M');
        self.last_cubic_ctrl = None;
        self.last_quad_ctrl = None;
    }

    fn close(&mut self, builder: &mut PathBuilder) {
        builder.close();
        self.cur = self.sub_start;
        self.need_move = true;
        self.prev_cmd = None;
        self.last_cmd = Some(b'Z');
        self.last_cubic_ctrl = None;
        self.last_quad_ctrl = None;
    }

    /// Start a drawing segment: re-open the subpath after a `Z`.
    fn begin(&mut self, builder: &mut PathBuilder) {
        ensure_move(builder, self.cur, &mut self.need_move);
    }

    /// Finish a drawing segment that ended at `to`.
    fn end(&mut self, cmd: u8, to: Point, cubic: Option<Point>, quad: Option<Point>) {
        self.cur = to;
        self.prev_cmd = Some(cmd);
        self.last_cmd = Some(cmd.to_ascii_uppercase());
        self.last_cubic_ctrl = cubic;
        self.last_quad_ctrl = quad;
    }

    /// The first control point of a smooth curve: the previous control point
    /// mirrored through the pen when the last command was one of `kinds`.
    fn reflected(&self, kinds: [u8; 2], ctrl: Option<Point>) -> Point {
        match (self.last_cmd.is_some_and(|c| kinds.contains(&c)), ctrl) {
            (true, Some((cx, cy))) => (2.0 * self.cur.0 - cx, 2.0 * self.cur.1 - cy),
            _ => self.cur,
        }
    }

    /// A point, absolute or relative to the pen.
    fn point(&self, p: &mut PathParser<'_>, rel: bool) -> Option<Point> {
        let x = p.number()?;
        let y = p.number()?;
        Some(if rel {
            (self.cur.0 + x, self.cur.1 + y)
        } else {
            (x, y)
        })
    }

    /// Run one command (`cmd` keeps its case: lower case is relative).
    fn run(&mut self, p: &mut PathParser<'_>, builder: &mut PathBuilder, cmd: u8) -> Option<()> {
        let rel = cmd.is_ascii_lowercase();
        match cmd.to_ascii_uppercase() {
            b'M' => {
                let to = self.point(p, rel)?;
                self.move_to(builder, rel, to);
            }
            b'L' => {
                let to = self.point(p, rel)?;
                self.begin(builder);
                builder.line_to(to.0, to.1);
                self.end(cmd, to, None, None);
            }
            b'H' => {
                let x = p.number()?;
                let to = (if rel { self.cur.0 + x } else { x }, self.cur.1);
                self.begin(builder);
                builder.line_to(to.0, to.1);
                self.end(cmd, to, None, None);
            }
            b'V' => {
                let y = p.number()?;
                let to = (self.cur.0, if rel { self.cur.1 + y } else { y });
                self.begin(builder);
                builder.line_to(to.0, to.1);
                self.end(cmd, to, None, None);
            }
            b'C' => {
                let c1 = self.point(p, rel)?;
                self.cubic(p, builder, cmd, c1)?;
            }
            b'S' => {
                let c1 = self.reflected(*b"CS", self.last_cubic_ctrl);
                // The reflected point is computed before the parser reads on: same pen.
                self.cubic(p, builder, cmd, c1)?;
            }
            b'Q' => {
                let c1 = self.point(p, rel)?;
                self.quad(p, builder, cmd, c1)?;
            }
            b'T' => {
                let c1 = self.reflected(*b"QT", self.last_quad_ctrl);
                self.quad(p, builder, cmd, c1)?;
            }
            b'A' => {
                let rx = p.number()?;
                let ry = p.number()?;
                let rot = p.number()?;
                let large = p.flag()?;
                let sweep = p.flag()?;
                let to = self.point(p, rel)?;
                self.begin(builder);
                append_arc(builder, self.cur, rx, ry, rot, large, sweep, to);
                self.end(cmd, to, None, None);
            }
            b'Z' => self.close(builder),
            _ => return None,
        }
        Some(())
    }

    /// Cubic to the point read next; `c1` is the first control (read or reflected).
    fn cubic(
        &mut self,
        p: &mut PathParser<'_>,
        builder: &mut PathBuilder,
        cmd: u8,
        c1: Point,
    ) -> Option<()> {
        let rel = cmd.is_ascii_lowercase();
        let c2 = self.point(p, rel)?;
        let to = self.point(p, rel)?;
        self.begin(builder);
        builder.cubic_to(c1.0, c1.1, c2.0, c2.1, to.0, to.1);
        self.end(cmd, to, Some(c2), None);
        Some(())
    }

    /// Quadratic to the point read next; `c1` is the control (read or reflected).
    fn quad(
        &mut self,
        p: &mut PathParser<'_>,
        builder: &mut PathBuilder,
        cmd: u8,
        c1: Point,
    ) -> Option<()> {
        let rel = cmd.is_ascii_lowercase();
        let to = self.point(p, rel)?;
        self.begin(builder);
        builder.quad_to(c1.0, c1.1, to.0, to.1);
        self.end(cmd, to, None, Some(c1));
        Some(())
    }
}

/// Parse SVG path data into `builder`. Returns `false` on malformed data.
pub(super) fn parse_path_data(d: &str, builder: &mut PathBuilder) -> bool {
    let mut p = PathParser::new(d);
    let mut state = PathState::default();
    loop {
        p.skip_sep();
        if p.pos >= p.bytes.len() {
            return true;
        }
        let Some(cmd) = state.next_command(&mut p) else {
            return false;
        };
        if state.run(&mut p, builder, cmd).is_none() {
            return false;
        }
    }
}

fn ensure_move(builder: &mut PathBuilder, cur: (f32, f32), need_move: &mut bool) {
    if *need_move {
        builder.move_to(cur.0, cur.1);
        *need_move = false;
    }
}

/// Convert an SVG endpoint-parameterized elliptical arc into cubic Bezier segments.
#[allow(
    clippy::too_many_arguments,
    reason = "one primitive per call, a parameter struct would have a single user"
)]
fn append_arc(
    builder: &mut PathBuilder,
    p0: (f32, f32),
    rx_in: f32,
    ry_in: f32,
    rotation_deg: f32,
    large_arc: bool,
    sweep: bool,
    p1: (f32, f32),
) {
    if (p0.0 - p1.0).abs() < 1e-6 && (p0.1 - p1.1).abs() < 1e-6 {
        return;
    }
    let mut rx = rx_in.abs();
    let mut ry = ry_in.abs();
    if rx <= 1e-6 || ry <= 1e-6 {
        builder.line_to(p1.0, p1.1);
        return;
    }
    let phi = rotation_deg.to_radians();
    let (sin_phi, cos_phi) = phi.sin_cos();

    let dx = (p0.0 - p1.0) / 2.0;
    let dy = (p0.1 - p1.1) / 2.0;
    let x1p = cos_phi * dx + sin_phi * dy;
    let y1p = -sin_phi * dx + cos_phi * dy;

    // Scale radii up if too small to span the endpoints.
    let lambda = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry);
    if lambda > 1.0 {
        let s = lambda.sqrt();
        rx *= s;
        ry *= s;
    }

    let rx2 = rx * rx;
    let ry2 = ry * ry;
    let num = rx2 * ry2 - rx2 * y1p * y1p - ry2 * x1p * x1p;
    let den = rx2 * y1p * y1p + ry2 * x1p * x1p;
    let coef = if den > 0.0 {
        let sign = if large_arc != sweep { 1.0 } else { -1.0 };
        sign * (num.max(0.0) / den).sqrt()
    } else {
        0.0
    };
    let cxp = coef * (rx * y1p / ry);
    let cyp = coef * (-ry * x1p / rx);
    let cx = cos_phi * cxp - sin_phi * cyp + (p0.0 + p1.0) / 2.0;
    let cy = sin_phi * cxp + cos_phi * cyp + (p0.1 + p1.1) / 2.0;

    let ux = (x1p - cxp) / rx;
    let uy = (y1p - cyp) / ry;
    let vx = (-x1p - cxp) / rx;
    let vy = (-y1p - cyp) / ry;
    let theta1 = uy.atan2(ux);
    let mut dtheta = (ux * vy - uy * vx).atan2(ux * vx + uy * vy);
    if !sweep && dtheta > 0.0 {
        dtheta -= std::f32::consts::TAU;
    } else if sweep && dtheta < 0.0 {
        dtheta += std::f32::consts::TAU;
    }

    let segments = (dtheta.abs() / std::f32::consts::FRAC_PI_2).ceil().max(1.0) as usize;
    let delta = dtheta / segments as f32;
    let alpha = (4.0 / 3.0) * (delta / 4.0).tan();
    let map = |x: f32, y: f32| -> (f32, f32) {
        (
            cx + cos_phi * rx * x - sin_phi * ry * y,
            cy + sin_phi * rx * x + cos_phi * ry * y,
        )
    };

    for i in 0..segments {
        let t1 = theta1 + delta * i as f32;
        let t2 = t1 + delta;
        let (s1, c1) = t1.sin_cos();
        let (s2, c2) = t2.sin_cos();
        let q1 = map(c1 - alpha * s1, s1 + alpha * c1);
        let q2 = map(c2 + alpha * s2, s2 - alpha * c2);
        let end = map(c2, s2);
        builder.cubic_to(q1.0, q1.1, q2.0, q2.1, end.0, end.1);
    }
}
