//! The Fluid kit's icons, drawn as vector strokes: a 24 px grid, 1.6 stroke, no fills except
//! small dots. Paths are parsed once and cached as polylines.

use std::collections::HashMap;
use std::sync::OnceLock;

use egui::epaint::{CornerRadius, PathShape, PathStroke, StrokeKind};
use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};

#[path = "icon_data.rs"]
mod data;

/// One drawing primitive of an icon. The first field is the animation part (unused here).
#[allow(dead_code)]
pub enum Prim {
    Path(u8, &'static str),
    Circle(u8, f32, f32, f32),
    Rect(u8, f32, f32, f32, f32, f32),
    Ellipse(u8, f32, f32, f32, f32),
}

enum Geom {
    Poly(Vec<Pos2>, bool),
    Circle(Pos2, f32),
    Rect(Rect, f32),
}

fn cache() -> &'static HashMap<&'static str, Vec<Geom>> {
    static CACHE: OnceLock<HashMap<&'static str, Vec<Geom>>> = OnceLock::new();
    CACHE.get_or_init(|| {
        data::ALL
            .iter()
            .map(|(name, prims)| {
                let mut out = Vec::new();
                for p in prims.iter() {
                    match p {
                        Prim::Path(_, d) => {
                            for (pts, closed) in parse_path(d) {
                                if pts.len() >= 2 {
                                    out.push(Geom::Poly(pts, closed));
                                }
                            }
                        }
                        Prim::Circle(_, cx, cy, r) => out.push(Geom::Circle(pos2(*cx, *cy), *r)),
                        Prim::Rect(_, x, y, w, h, rx) => out.push(Geom::Rect(Rect::from_min_size(pos2(*x, *y), vec2(*w, *h)), *rx)),
                        Prim::Ellipse(_, cx, cy, rx, ry) => {
                            let pts: Vec<Pos2> = (0..40)
                                .map(|i| {
                                    let a = i as f32 / 40.0 * std::f32::consts::TAU;
                                    pos2(cx + rx * a.cos(), cy + ry * a.sin())
                                })
                                .collect();
                            out.push(Geom::Poly(pts, true));
                        }
                    }
                }
                (*name, out)
            })
            .collect()
    })
}

/// Paint icon `name` into the square `rect`.
pub fn paint(painter: &Painter, name: &str, rect: Rect, color: Color32) {
    let Some(geoms) = cache().get(name) else { return };
    let s = rect.width().min(rect.height()) / 24.0;
    let origin = rect.center() - vec2(12.0 * s, 12.0 * s);
    let width = (1.6 * s).max(1.1);
    let stroke = Stroke::new(width, color);
    let map = |p: Pos2| origin + vec2(p.x * s, p.y * s);
    for g in geoms {
        match g {
            Geom::Poly(pts, closed) => {
                let points: Vec<Pos2> = pts.iter().map(|p| map(*p)).collect();
                let shape = PathShape { points, closed: *closed, fill: Color32::TRANSPARENT, stroke: PathStroke::new(width, color) };
                painter.add(Shape::Path(shape));
            }
            Geom::Circle(c, r) => {
                if *r <= 1.3 {
                    painter.circle_filled(map(*c), r * s + width * 0.5, color);
                } else {
                    painter.circle_stroke(map(*c), r * s, stroke);
                }
            }
            Geom::Rect(r, rx) => {
                let rr = Rect::from_min_max(map(r.min), map(r.max));
                painter.rect_stroke(rr, CornerRadius::same((rx * s).round().clamp(0.0, 255.0) as u8), stroke, StrokeKind::Middle);
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// SVG path data
// ---------------------------------------------------------------------------------------------

struct Lexer<'a> {
    s: &'a [u8],
    i: usize,
}

impl<'a> Lexer<'a> {
    fn skip(&mut self) {
        while self.i < self.s.len() && (self.s[self.i].is_ascii_whitespace() || self.s[self.i] == b',') {
            self.i += 1;
        }
    }
    fn command(&mut self) -> Option<u8> {
        self.skip();
        let c = *self.s.get(self.i)?;
        if c.is_ascii_alphabetic() && c != b'e' && c != b'E' {
            self.i += 1;
            Some(c)
        } else {
            None
        }
    }
    fn at_number(&mut self) -> bool {
        self.skip();
        matches!(self.s.get(self.i), Some(c) if c.is_ascii_digit() || *c == b'-' || *c == b'+' || *c == b'.')
    }
    fn number(&mut self) -> Option<f32> {
        self.skip();
        let start = self.i;
        if matches!(self.s.get(self.i), Some(b'-') | Some(b'+')) {
            self.i += 1;
        }
        let mut seen_dot = false;
        let mut seen_digit = false;
        while let Some(&c) = self.s.get(self.i) {
            if c.is_ascii_digit() {
                seen_digit = true;
                self.i += 1;
            } else if c == b'.' && !seen_dot {
                seen_dot = true;
                self.i += 1;
            } else if (c == b'e' || c == b'E') && seen_digit {
                self.i += 1;
                if matches!(self.s.get(self.i), Some(b'-') | Some(b'+')) {
                    self.i += 1;
                }
            } else {
                break;
            }
        }
        std::str::from_utf8(&self.s[start..self.i]).ok()?.parse().ok()
    }
    fn flag(&mut self) -> Option<bool> {
        self.skip();
        let c = *self.s.get(self.i)?;
        self.i += 1;
        match c {
            b'0' => Some(false),
            b'1' => Some(true),
            _ => None,
        }
    }
}

/// Parse SVG path data into polylines (in path units) with a closed flag each.
pub fn parse_path(d: &str) -> Vec<(Vec<Pos2>, bool)> {
    let mut out: Vec<(Vec<Pos2>, bool)> = Vec::new();
    let mut lx = Lexer { s: d.as_bytes(), i: 0 };
    let mut cur = pos2(0.0, 0.0);
    let mut start = cur;
    let mut pts: Vec<Pos2> = Vec::new();
    let mut last_ctrl: Option<Pos2> = None;
    let mut last_cmd = b'M';
    let flush = |pts: &mut Vec<Pos2>, out: &mut Vec<(Vec<Pos2>, bool)>, closed: bool| {
        if pts.len() >= 2 {
            out.push((std::mem::take(pts), closed));
        } else {
            pts.clear();
        }
    };
    loop {
        let cmd = match lx.command() {
            Some(c) => c,
            None => {
                if lx.at_number() {
                    // Implicit repetition; a moveto repeats as a lineto.
                    match last_cmd {
                        b'M' => b'L',
                        b'm' => b'l',
                        c => c,
                    }
                } else {
                    break;
                }
            }
        };
        let rel = cmd.is_ascii_lowercase();
        let base = if rel { cur } else { pos2(0.0, 0.0) };
        match cmd.to_ascii_uppercase() {
            b'M' => {
                let (Some(x), Some(y)) = (lx.number(), lx.number()) else { break };
                flush(&mut pts, &mut out, false);
                cur = pos2(base.x + x, base.y + y);
                start = cur;
                pts.push(cur);
                last_ctrl = None;
            }
            b'L' => {
                let (Some(x), Some(y)) = (lx.number(), lx.number()) else { break };
                cur = pos2(base.x + x, base.y + y);
                pts.push(cur);
                last_ctrl = None;
            }
            b'H' => {
                let Some(x) = lx.number() else { break };
                cur = pos2(if rel { cur.x + x } else { x }, cur.y);
                pts.push(cur);
                last_ctrl = None;
            }
            b'V' => {
                let Some(y) = lx.number() else { break };
                cur = pos2(cur.x, if rel { cur.y + y } else { y });
                pts.push(cur);
                last_ctrl = None;
            }
            b'C' | b'S' => {
                let smooth = cmd.eq_ignore_ascii_case(&b'S');
                let c1 = if smooth {
                    match last_ctrl {
                        Some(lc) if matches!(last_cmd.to_ascii_uppercase(), b'C' | b'S') => pos2(2.0 * cur.x - lc.x, 2.0 * cur.y - lc.y),
                        _ => cur,
                    }
                } else {
                    let (Some(x), Some(y)) = (lx.number(), lx.number()) else { break };
                    pos2(base.x + x, base.y + y)
                };
                let (Some(x2), Some(y2), Some(x), Some(y)) = (lx.number(), lx.number(), lx.number(), lx.number()) else { break };
                let c2 = pos2(base.x + x2, base.y + y2);
                let end = pos2(base.x + x, base.y + y);
                if pts.is_empty() {
                    pts.push(cur);
                }
                for i in 1..=12 {
                    let t = i as f32 / 12.0;
                    let u = 1.0 - t;
                    let p = cur.to_vec2() * (u * u * u)
                        + c1.to_vec2() * (3.0 * u * u * t)
                        + c2.to_vec2() * (3.0 * u * t * t)
                        + end.to_vec2() * (t * t * t);
                    pts.push(p.to_pos2());
                }
                last_ctrl = Some(c2);
                cur = end;
            }
            b'Q' | b'T' => {
                let smooth = cmd.eq_ignore_ascii_case(&b'T');
                let c = if smooth {
                    match last_ctrl {
                        Some(lc) if matches!(last_cmd.to_ascii_uppercase(), b'Q' | b'T') => pos2(2.0 * cur.x - lc.x, 2.0 * cur.y - lc.y),
                        _ => cur,
                    }
                } else {
                    let (Some(x), Some(y)) = (lx.number(), lx.number()) else { break };
                    pos2(base.x + x, base.y + y)
                };
                let (Some(x), Some(y)) = (lx.number(), lx.number()) else { break };
                let end = pos2(base.x + x, base.y + y);
                if pts.is_empty() {
                    pts.push(cur);
                }
                for i in 1..=10 {
                    let t = i as f32 / 10.0;
                    let u = 1.0 - t;
                    let p = cur.to_vec2() * (u * u) + c.to_vec2() * (2.0 * u * t) + end.to_vec2() * (t * t);
                    pts.push(p.to_pos2());
                }
                last_ctrl = Some(c);
                cur = end;
            }
            b'A' => {
                let (Some(rx), Some(ry), Some(rot)) = (lx.number(), lx.number(), lx.number()) else { break };
                let (Some(large), Some(sweep)) = (lx.flag(), lx.flag()) else { break };
                let (Some(x), Some(y)) = (lx.number(), lx.number()) else { break };
                let end = pos2(base.x + x, base.y + y);
                if pts.is_empty() {
                    pts.push(cur);
                }
                arc_points(&mut pts, cur, end, rx, ry, rot, large, sweep);
                cur = end;
                last_ctrl = None;
            }
            b'Z' => {
                if !pts.is_empty() {
                    flush(&mut pts, &mut out, true);
                }
                cur = start;
                pts.push(cur);
                last_ctrl = None;
            }
            _ => break,
        }
        last_cmd = cmd;
    }
    flush(&mut pts, &mut out, false);
    out
}

/// Append points of an SVG elliptical arc (endpoint parameterisation, SVG spec F.6.5).
#[allow(clippy::too_many_arguments)]
fn arc_points(pts: &mut Vec<Pos2>, p0: Pos2, p1: Pos2, rx: f32, ry: f32, rot_deg: f32, large: bool, sweep: bool) {
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    if rx < 1e-6 || ry < 1e-6 || p0 == p1 {
        pts.push(p1);
        return;
    }
    let phi = rot_deg.to_radians();
    let (sin_phi, cos_phi) = phi.sin_cos();
    let dx = (p0.x - p1.x) / 2.0;
    let dy = (p0.y - p1.y) / 2.0;
    let x1 = cos_phi * dx + sin_phi * dy;
    let y1 = -sin_phi * dx + cos_phi * dy;
    let lambda = (x1 * x1) / (rx * rx) + (y1 * y1) / (ry * ry);
    if lambda > 1.0 {
        let s = lambda.sqrt();
        rx *= s;
        ry *= s;
    }
    let num = rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1;
    let den = rx * rx * y1 * y1 + ry * ry * x1 * x1;
    let mut coef = if den.abs() < 1e-12 { 0.0 } else { (num / den).max(0.0).sqrt() };
    if large == sweep {
        coef = -coef;
    }
    let cxp = coef * (rx * y1 / ry);
    let cyp = coef * -(ry * x1 / rx);
    let cx = cos_phi * cxp - sin_phi * cyp + (p0.x + p1.x) / 2.0;
    let cy = sin_phi * cxp + cos_phi * cyp + (p0.y + p1.y) / 2.0;
    let angle = |ux: f32, uy: f32, vx: f32, vy: f32| -> f32 {
        let dot = ux * vx + uy * vy;
        let len = (ux * ux + uy * uy).sqrt() * (vx * vx + vy * vy).sqrt();
        let mut a = (dot / len).clamp(-1.0, 1.0).acos();
        if ux * vy - uy * vx < 0.0 {
            a = -a;
        }
        a
    };
    let theta1 = angle(1.0, 0.0, (x1 - cxp) / rx, (y1 - cyp) / ry);
    let mut dtheta = angle((x1 - cxp) / rx, (y1 - cyp) / ry, (-x1 - cxp) / rx, (-y1 - cyp) / ry);
    if !sweep && dtheta > 0.0 {
        dtheta -= std::f32::consts::TAU;
    } else if sweep && dtheta < 0.0 {
        dtheta += std::f32::consts::TAU;
    }
    let steps = ((dtheta.abs() / std::f32::consts::TAU) * 32.0).ceil().max(4.0) as usize;
    for i in 1..=steps {
        let t = theta1 + dtheta * (i as f32 / steps as f32);
        let (st, ct) = t.sin_cos();
        pts.push(pos2(cx + rx * ct * cos_phi - ry * st * sin_phi, cy + rx * ct * sin_phi + ry * st * cos_phi));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_compact_paths() {
        let p = parse_path("M14 4c3 .3 5.7 3 6 6-2 4-5.5 6.5-9 7.5L7.500 13c1-3.500 2.500-7 6.500-9z");
        assert_eq!(p.len(), 1);
        assert!(p[0].1, "closed");
        let last = *p[0].0.last().unwrap();
        assert!((last.x - 14.0).abs() < 0.01 && (last.y - 4.0).abs() < 0.01, "{last:?}");
        let m = parse_path("m20 20-4.5-4.5");
        assert_eq!(m[0].0, vec![pos2(20.0, 20.0), pos2(15.5, 15.5)]);
        let two = parse_path("M8.5 5v14M15.5 5v14");
        assert_eq!(two.len(), 2);
    }

    #[test]
    fn arcs_end_where_they_should() {
        let p = parse_path("M19.5 14.2A7.8 7.8 0 0 1 9.8 4.5");
        let end = *p[0].0.last().unwrap();
        assert!((end.x - 9.8).abs() < 0.01 && (end.y - 4.5).abs() < 0.01);
        let q = parse_path("M3.5 7a2 2 0 0 1 2-2h3.6");
        assert!(q[0].0.len() > 4);
    }

    #[test]
    fn every_icon_has_geometry() {
        for (name, _) in data::ALL {
            assert!(!cache()[name].is_empty(), "{name}");
        }
        assert!(cache().contains_key("search") && !cache().contains_key("nope"));
    }
}
