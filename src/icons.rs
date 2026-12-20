//! Interface icons as Direct2D path geometries, parsed once from SVG path data on a 24-unit grid.
//! Icon paths are Lucide (ISC license, see licenses/LICENSE-lucide.txt); <rect> and <circle> are rewritten as paths.
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;

/// A point value of the type Direct2D expects (windows_numerics is not a direct dependency).
macro_rules! pt {
    ($x:expr, $y:expr) => {{
        let mut p = D2D1_ELLIPSE::default().point;
        p.X = $x;
        p.Y = $y;
        p
    }};
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Seg {
    Move(f32, f32),
    Line(f32, f32),
    Cubic([f32; 6]),
    Quad([f32; 4]),
    /// rx, ry, x-axis rotation (degrees), large arc, sweep (clockwise on screen), end x, end y.
    Arc(f32, f32, f32, bool, bool, f32, f32),
    Close,
}

struct Lexer<'a> {
    b: &'a [u8],
    i: usize,
}

impl Lexer<'_> {
    fn skip(&mut self) {
        while self.i < self.b.len() && (self.b[self.i].is_ascii_whitespace() || self.b[self.i] == b',') {
            self.i += 1;
        }
    }

    fn command(&mut self) -> Option<u8> {
        self.skip();
        let c = *self.b.get(self.i)?;
        c.is_ascii_alphabetic().then(|| {
            self.i += 1;
            c
        })
    }

    fn at_number(&mut self) -> bool {
        self.skip();
        self.b.get(self.i).is_some_and(|c| c.is_ascii_digit() || matches!(c, b'.' | b'-' | b'+'))
    }

    fn number(&mut self) -> f32 {
        self.skip();
        let start = self.i;
        let b = self.b;
        if matches!(b.get(self.i), Some(b'-' | b'+')) {
            self.i += 1;
        }
        let mut dot = false;
        while let Some(&c) = b.get(self.i) {
            if c.is_ascii_digit() || (c == b'.' && !dot) {
                dot |= c == b'.';
                self.i += 1;
            } else if matches!(c, b'e' | b'E') {
                self.i += 1;
                if matches!(b.get(self.i), Some(b'-' | b'+')) {
                    self.i += 1;
                }
            } else {
                break;
            }
        }
        std::str::from_utf8(&b[start..self.i]).ok().and_then(|s| s.parse().ok()).unwrap_or(0.0)
    }

    /// Arc flags may be packed without separators ("a1 1 0 01 2 2").
    fn flag(&mut self) -> bool {
        self.skip();
        let f = self.b.get(self.i) == Some(&b'1');
        self.i += 1;
        f
    }
}

/// SVG path data to absolute segments. Unknown commands end the parse.
pub fn parse(d: &str) -> Vec<Seg> {
    let mut lx = Lexer { b: d.as_bytes(), i: 0 };
    let mut out = Vec::new();
    let (mut x, mut y, mut sx, mut sy) = (0f32, 0f32, 0f32, 0f32);
    // Last control point of a cubic (for S) or quadratic (for T) segment.
    let (mut last_c, mut last_q): (Option<(f32, f32)>, Option<(f32, f32)>) = (None, None);
    let mut cmd = 0u8;
    loop {
        if let Some(c) = lx.command() {
            cmd = c;
        } else if !lx.at_number() || cmd == 0 {
            break;
        }
        let rel = cmd.is_ascii_lowercase();
        let (ox, oy) = if rel { (x, y) } else { (0.0, 0.0) };
        let (mut c_next, mut q_next) = (None, None);
        match cmd.to_ascii_uppercase() {
            b'M' => {
                (x, y) = (ox + lx.number(), oy + lx.number());
                (sx, sy) = (x, y);
                out.push(Seg::Move(x, y));
                cmd = if rel { b'l' } else { b'L' }; // further pairs are lines
            }
            b'L' => {
                (x, y) = (ox + lx.number(), oy + lx.number());
                out.push(Seg::Line(x, y));
            }
            b'H' => {
                x = ox + lx.number();
                out.push(Seg::Line(x, y));
            }
            b'V' => {
                y = (if rel { y } else { 0.0 }) + lx.number();
                out.push(Seg::Line(x, y));
            }
            b'C' | b'S' => {
                let (x1, y1) = if cmd.to_ascii_uppercase() == b'C' {
                    (ox + lx.number(), oy + lx.number())
                } else {
                    last_c.map_or((x, y), |(cx, cy)| (2.0 * x - cx, 2.0 * y - cy))
                };
                let (x2, y2) = (ox + lx.number(), oy + lx.number());
                (x, y) = (ox + lx.number(), oy + lx.number());
                out.push(Seg::Cubic([x1, y1, x2, y2, x, y]));
                c_next = Some((x2, y2));
            }
            b'Q' | b'T' => {
                let (x1, y1) = if cmd.to_ascii_uppercase() == b'Q' {
                    (ox + lx.number(), oy + lx.number())
                } else {
                    last_q.map_or((x, y), |(cx, cy)| (2.0 * x - cx, 2.0 * y - cy))
                };
                (x, y) = (ox + lx.number(), oy + lx.number());
                out.push(Seg::Quad([x1, y1, x, y]));
                q_next = Some((x1, y1));
            }
            b'A' => {
                let (rx, ry, rot) = (lx.number(), lx.number(), lx.number());
                let (large, sweep) = (lx.flag(), lx.flag());
                (x, y) = (ox + lx.number(), oy + lx.number());
                out.push(Seg::Arc(rx, ry, rot, large, sweep, x, y));
            }
            b'Z' => {
                (x, y) = (sx, sy);
                out.push(Seg::Close);
                cmd = 0; // Z takes no numbers
            }
            _ => break,
        }
        (last_c, last_q) = (c_next, q_next);
    }
    out
}

/// One hollow geometry from several path strings (24-unit space).
pub fn geometry(factory: &ID2D1Factory, paths: &[&str]) -> windows::core::Result<ID2D1PathGeometry> {
    geometry_xf(factory, paths, 1.0, 1.0, 0.0, 0.0)
}

/// `geometry` with every point mapped to (x * sx + tx, y * sy + ty), so strokes keep their width.
pub fn geometry_xf(factory: &ID2D1Factory, paths: &[&str], sx: f32, sy: f32, tx: f32, ty: f32) -> windows::core::Result<ID2D1PathGeometry> {
    macro_rules! p {
        ($x:expr, $y:expr) => {
            pt!($x * sx + tx, $y * sy + ty)
        };
    }
    unsafe {
        let g = factory.CreatePathGeometry()?;
        let sink = g.Open()?;
        for d in paths {
            let mut open = false;
            let (mut fx, mut fy) = (0.0, 0.0);
            for s in parse(d) {
                if !open && !matches!(s, Seg::Move(..) | Seg::Close) {
                    sink.BeginFigure(p!(fx, fy), D2D1_FIGURE_BEGIN_HOLLOW);
                    open = true;
                }
                match s {
                    Seg::Move(x, y) => {
                        if open {
                            sink.EndFigure(D2D1_FIGURE_END_OPEN);
                        }
                        sink.BeginFigure(p!(x, y), D2D1_FIGURE_BEGIN_HOLLOW);
                        (fx, fy, open) = (x, y, true);
                    }
                    Seg::Line(x, y) => sink.AddLine(p!(x, y)),
                    Seg::Cubic(c) => sink.AddBezier(&D2D1_BEZIER_SEGMENT { point1: p!(c[0], c[1]), point2: p!(c[2], c[3]), point3: p!(c[4], c[5]) }),
                    Seg::Quad(c) => sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT { point1: p!(c[0], c[1]), point2: p!(c[2], c[3]) }),
                    Seg::Arc(rx, ry, rot, large, sweep, x, y) => sink.AddArc(&D2D1_ARC_SEGMENT {
                        point: p!(x, y),
                        size: D2D_SIZE_F { width: rx * sx.abs(), height: ry * sy.abs() },
                        rotationAngle: rot,
                        sweepDirection: if sweep { D2D1_SWEEP_DIRECTION_CLOCKWISE } else { D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE },
                        arcSize: if large { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
                    }),
                    Seg::Close => {
                        if open {
                            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                            open = false;
                        }
                    }
                }
            }
            if open {
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
            }
        }
        sink.Close()?;
        Ok(g)
    }
}

/// Round caps and joins, as Lucide and the brand strokes use.
pub fn round_stroke(factory: &ID2D1Factory) -> windows::core::Result<ID2D1StrokeStyle> {
    let p = D2D1_STROKE_STYLE_PROPERTIES {
        startCap: D2D1_CAP_STYLE_ROUND,
        endCap: D2D1_CAP_STYLE_ROUND,
        dashCap: D2D1_CAP_STYLE_ROUND,
        lineJoin: D2D1_LINE_JOIN_ROUND,
        miterLimit: 10.0,
        dashStyle: D2D1_DASH_STYLE_SOLID,
        dashOffset: 0.0,
    };
    unsafe { factory.CreateStrokeStyle(&p, None) }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    X,
    Keyboard,
    Mouse,
    Power,
    Funnel,
    Key,
    Activity,
    Eye,
    EyeOff,
    Check,
    Clock,
    Ban,
    Plus,
    Languages,
    ChevronDown,
    LogOut,
}

impl Icon {
    pub const ALL: [Icon; 16] = [
        Icon::X, Icon::Keyboard, Icon::Mouse, Icon::Power, Icon::Funnel, Icon::Key, Icon::Activity, Icon::Eye,
        Icon::EyeOff, Icon::Check, Icon::Clock, Icon::Ban, Icon::Plus, Icon::Languages, Icon::ChevronDown, Icon::LogOut,
    ];

    pub fn paths(self) -> &'static [&'static str] {
        match self {
            Icon::X => &["M18 6 6 18M6 6l12 12"],
            Icon::Keyboard => &["M4 4h16a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2z", "M10 8h.01M12 12h.01M14 8h.01M16 12h.01M18 8h.01M6 8h.01M7 16h10M8 12h.01"],
            Icon::Mouse => &["M12 2a7 7 0 0 1 7 7v6a7 7 0 0 1-14 0V9a7 7 0 0 1 7-7z", "M12 6v4"],
            Icon::Power => &["M12 2v10M18.4 6.6a9 9 0 1 1-12.77.04"],
            Icon::Funnel => &["M10 20a1 1 0 0 0 .553.895l2 1A1 1 0 0 0 14 21v-7a2 2 0 0 1 .517-1.341L21.74 4.67A1 1 0 0 0 21 3H3a1 1 0 0 0-.742 1.67l7.225 7.989A2 2 0 0 1 10 14z"],
            Icon::Key => &["M16 8a5 5 0 1 1-3 9L3 21v-4l5-5a5 5 0 0 1 8-4Z", "M16 8h.01M5 17l2 2"],
            Icon::Activity => &["M22 12h-2.48a2 2 0 0 0-1.93 1.46l-2.35 8.36a.25.25 0 0 1-.48 0L9.24 2.18a.25.25 0 0 0-.48 0l-2.35 8.36A2 2 0 0 1 4.49 12H2"],
            Icon::Eye => &["M2.062 12.348a1 1 0 0 1 0-.696 10.75 10.75 0 0 1 19.876 0 1 1 0 0 1 0 .696 10.75 10.75 0 0 1-19.876 0", "M9 12a3 3 0 1 0 6 0a3 3 0 1 0-6 0"],
            Icon::EyeOff => &["M10.733 5.076a10.744 10.744 0 0 1 11.205 6.575 1 1 0 0 1 0 .696 10.747 10.747 0 0 1-1.444 2.49M14.084 14.158a3 3 0 0 1-4.242-4.242M17.479 17.499a10.75 10.75 0 0 1-15.417-5.151 1 1 0 0 1 0-.696 10.75 10.75 0 0 1 4.446-5.143M2 2l20 20"],
            Icon::Check => &["M20 6 9 17l-5-5"],
            Icon::Clock => &["M2 12a10 10 0 1 0 20 0a10 10 0 1 0 -20 0M12 6v6l4 2"],
            Icon::Ban => &["M2 12a10 10 0 1 0 20 0a10 10 0 1 0 -20 0M4.9 4.9l14.2 14.2"],
            Icon::Plus => &["M12 5v14M5 12h14"],
            Icon::Languages => &["m5 8 6 6m-7 0 6-6 2-5M2 5h12M7 2v3M14 22l5-11 5 11m-8-4h6"],
            Icon::ChevronDown => &["m6 9 6 6 6-6"],
            Icon::LogOut => &["M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4M16 17l5-5-5-5M21 12H9"],
        }
    }
}

/// The brand brow over the counter: viewBox (23, 5, 50, 21), stroke 7 with round ends.
pub const BROW: &str = "M 28 19 L 38.068569854 12.287620097 A 4 4 0 0 1 42.076225021 12.038112511 L 53.923774979 17.961887489 A 4 4 0 0 0 57.931430146 17.712379903 L 68 11";
pub const BROW_BOX: (f32, f32, f32, f32) = (23.0, 5.0, 50.0, 21.0);

#[cfg(test)]
mod tests {
    use super::*;
    use Seg::*;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn relative_implicit_and_packed_numbers() {
        assert_eq!(parse("M18 6 6 18M6 6l12 12"), [Move(18.0, 6.0), Line(6.0, 18.0), Move(6.0, 6.0), Line(18.0, 18.0)]);
        assert_eq!(parse("m5 8 6 6m-7 0 6-6 2-5"), [Move(5.0, 8.0), Line(11.0, 14.0), Move(4.0, 14.0), Line(10.0, 8.0), Line(12.0, 3.0)]);
        assert_eq!(parse("M10 8h.01"), [Move(10.0, 8.0), Line(10.01, 8.0)]);
        assert_eq!(parse("M1 1a1 1 0 01 2 2"), [Move(1.0, 1.0), Arc(1.0, 1.0, 0.0, false, true, 3.0, 3.0)]);
        assert_eq!(parse("M0 0L1e1 -2E-1Z L1 1"), [Move(0.0, 0.0), Line(10.0, -0.2), Close, Line(1.0, 1.0)]);
    }

    #[test]
    fn funnel_eye_languages() {
        let f = parse(Icon::Funnel.paths()[0]);
        assert_eq!(f.len(), 13);
        let Arc(.., x, y) = f[1] else { panic!("{:?}", f[1]) };
        assert!(close(x, 10.553) && close(y, 20.895));
        assert_eq!(f[12], Close);
        let e = parse(Icon::Eye.paths()[0]);
        assert_eq!(e.len(), 5);
        let Arc(rx, _, _, large, sweep, x, y) = e[2] else { panic!() };
        assert!(close(rx, 10.75) && !large && sweep && close(x, 21.938) && close(y, 11.652));
        let l = parse(Icon::Languages.paths()[0]);
        assert_eq!(l.len(), 14);
        assert_eq!(l[13], Line(22.0, 18.0));
    }

    #[test]
    fn smooth_curves_reflect_control_points() {
        assert_eq!(parse("M0 0C1 1 2 1 3 0S5 -1 6 0"), [Move(0.0, 0.0), Cubic([1.0, 1.0, 2.0, 1.0, 3.0, 0.0]), Cubic([4.0, -1.0, 5.0, -1.0, 6.0, 0.0])]);
        assert_eq!(parse("M0 0Q1 1 2 0T4 0"), [Move(0.0, 0.0), Quad([1.0, 1.0, 2.0, 0.0]), Quad([3.0, -1.0, 4.0, 0.0])]);
    }

    #[test]
    fn every_icon_builds() {
        unsafe {
            let f: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).unwrap();
            for i in Icon::ALL {
                geometry(&f, i.paths()).unwrap();
            }
            geometry(&f, &[BROW]).unwrap();
            round_stroke(&f).unwrap();
        }
    }
}
