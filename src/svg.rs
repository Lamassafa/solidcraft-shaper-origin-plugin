//! Shaper Origin's SVG: cut types by colour, depths in the `shaper:` namespace.
//!
//! - outside cut: black fill, black stroke
//! - inside cut: white fill, black stroke
//! - pocket: grey fill, no stroke
//!
//! Each path also carries `shaper:cutType` and `shaper:cutDepth`, which Origin (Jenner update and
//! later) and Shaper Studio read, so the depths come across without retyping them.

use crate::geom::{CutType, P2, Part};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Units {
    Mm,
    In,
}

impl Units {
    fn per_mm(self) -> f64 {
        match self {
            Units::Mm => 1.0,
            Units::In => 1.0 / 25.4,
        }
    }
    fn suffix(self) -> &'static str {
        match self {
            Units::Mm => "mm",
            Units::In => "in",
        }
    }
}

pub struct Named<'a> {
    pub name: &'a str,
    pub part: &'a Part,
}

fn num(x: f64) -> String {
    let s = format!("{:.4}", if x.abs() < 5e-5 { 0.0 } else { x });
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-" { "0".into() } else { s.into() }
}

fn escape(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '&' => "&amp;".into(),
            '<' => "&lt;".into(),
            '>' => "&gt;".into(),
            '"' => "&quot;".into(),
            '\'' => "&apos;".into(),
            c if c.is_control() => " ".into(),
            c => c.to_string(),
        })
        .collect()
}

/// Text safe inside an XML comment.
fn comment(s: &str) -> String {
    let mut t = s.replace("--", "- -");
    if t.ends_with('-') {
        t.push(' ');
    }
    t
}

fn bounds(part: &Part) -> ([f64; 2], [f64; 2]) {
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    for c in &part.cuts {
        for p in c.loops.iter().flatten() {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
    }
    (lo, hi)
}

/// The parts side by side, left to right, `gap` mm apart, tops aligned.
pub fn write(parts: &[Named], units: Units, gap: f64, notes: &[String]) -> String {
    let k = units.per_mm();
    let boxes: Vec<_> = parts.iter().map(|p| bounds(p.part)).collect();
    let height = boxes.iter().map(|(lo, hi)| hi[1] - lo[1]).fold(0.0, f64::max);
    let mut x = 0.0;
    let mut body = String::new();
    for (p, (lo, hi)) in parts.iter().zip(&boxes) {
        // Model (x, y) to SVG (x, y): SVG y grows downwards.
        let at = |q: P2| [(q[0] - lo[0] + x) * k, (hi[1] - q[1]) * k];
        body.push_str(&format!(
            "  <g id=\"{}\" shaper:thickness=\"{}{}\">\n",
            escape(p.name),
            num(p.part.thickness * k),
            units.suffix()
        ));
        for cut in &p.part.cuts {
            let mut d = String::new();
            for l in &cut.loops {
                for (i, q) in l.iter().enumerate() {
                    let [sx, sy] = at(*q);
                    d.push_str(if i == 0 { "M" } else { " L" });
                    d.push_str(&format!("{} {}", num(sx), num(sy)));
                }
                d.push_str(" Z ");
            }
            let (kind, style) = match cut.kind {
                CutType::Outside => ("outside", "fill=\"#000000\" stroke=\"#000000\""),
                CutType::Inside => ("inside", "fill=\"#FFFFFF\" stroke=\"#000000\""),
                CutType::Pocket => ("pocket", "fill=\"#7F7F7F\" stroke=\"none\" fill-rule=\"evenodd\""),
            };
            body.push_str(&format!(
                "    <path d=\"{}\" {style} stroke-width=\"{}\" shaper:cutType=\"{kind}\" shaper:cutDepth=\"{}{}\"/>\n",
                d.trim_end(),
                num(0.1 * k),
                num(cut.depth * k),
                units.suffix(),
            ));
        }
        body.push_str("  </g>\n");
        x += hi[0] - lo[0] + gap;
    }
    let width = (x - gap).max(0.0);
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n");
    out.push_str("<!-- Shaper Origin cut file exported from SolidCraft by the shaper-origin-svg plugin -->\n");
    for n in notes {
        out.push_str(&format!("<!-- {} -->\n", comment(n)));
    }
    out.push_str(&format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:shaper=\"http://www.shapertools.com/namespaces/shaper\" version=\"1.1\" width=\"{w}{u}\" height=\"{h}{u}\" viewBox=\"0 0 {w} {h}\">\n",
        w = num(width * k),
        h = num(height * k),
        u = units.suffix()
    ));
    out.push_str(&body);
    out.push_str("</svg>\n");
    out
}
