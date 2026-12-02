//! From a body's triangle mesh and a cutting direction to Shaper Origin cuts.
//!
//! Looking down the cutting direction onto the part (as Origin sees the stock):
//! - the flat face pointing away from the cutter with the largest area is the part's underside;
//!   its outer loops are the part outline (an outside cut) and its inner loops are through holes
//!   (inside cuts), both as deep as the part is thick;
//! - every flat face pointing at the cutter that lies between the top and the underside is a
//!   pocket floor; its loops, read even-odd, are a pocket as deep as the floor lies below the top.
//!
//! Nothing here knows about SolidCraft, so it is tested natively.

use std::collections::HashMap;

use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::float::simplify::SimplifyShape;
use i_overlay::float::single::SingleFloatOverlay;

pub type V3 = [f64; 3];
pub type P2 = [f64; 2];

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn length(a: V3) -> f64 {
    dot(a, a).sqrt()
}
fn scale(a: V3, k: f64) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}
pub fn normalize(a: V3) -> Option<V3> {
    let l = length(a);
    (l.is_finite() && l > 1e-12).then(|| scale(a, 1.0 / l))
}

/// Two unit normals closer than this (1 - cos) count as the same direction: about 0.08°.
const PARALLEL: f64 = 1e-6;
/// Flat areas whose heights differ by less than this (mm) are one level.
const LEVEL: f64 = 1e-3;

pub struct Mesh {
    pub positions: Vec<V3>,
    pub triangles: Vec<[u32; 3]>,
}

struct Tri {
    idx: [u32; 3],
    normal: V3,
    area: f64,
    centroid: V3,
}

fn triangles(mesh: &Mesh) -> Vec<Tri> {
    let n = mesh.positions.len();
    mesh.triangles
        .iter()
        .filter(|t| t.iter().all(|&i| (i as usize) < n))
        .filter_map(|t| {
            let [a, b, c] = t.map(|i| mesh.positions[i as usize]);
            let cr = cross(sub(b, a), sub(c, a));
            let area = length(cr) / 2.0;
            let normal = normalize(cr)?;
            (area > 1e-12).then(|| Tri {
                idx: *t,
                normal,
                area,
                centroid: scale([a[0] + b[0] + c[0], a[1] + b[1] + c[1], a[2] + b[2] + c[2]], 1.0 / 3.0),
            })
        })
        .collect()
}

/// A flat area at one height: the triangles facing one way whose plane lies there.
struct Level {
    height: f64,
    area: f64,
    tris: Vec<usize>,
}

/// Group triangles (indexes into `tris`) by the height of their plane along `n`.
fn levels(tris: &[Tri], members: &[usize], n: V3) -> Vec<Level> {
    let mut by_height: Vec<(f64, usize)> = members.iter().map(|&i| (dot(tris[i].centroid, n), i)).collect();
    by_height.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<Level> = Vec::new();
    for (h, i) in by_height {
        match out.last_mut() {
            Some(l) if (h - l.height).abs() <= LEVEL => {
                l.area += tris[i].area;
                l.tris.push(i);
            }
            _ => out.push(Level { height: h, area: tris[i].area, tris: vec![i] }),
        }
    }
    out
}

/// The cutting direction for a part with no face or side chosen: the axis of the largest flat
/// area, pointing at the side with more flat levels (where its pockets are). On a tie the side
/// pointing up (+Z, then +Y, then +X) wins.
pub fn auto_direction(mesh: &Mesh) -> Option<V3> {
    let tris = triangles(mesh);
    let key = |n: V3| n.map(|c| (c * 1e5).round() as i64);
    let mut area: HashMap<[i64; 3], (V3, f64)> = HashMap::new();
    for t in &tris {
        area.entry(key(t.normal)).or_insert((t.normal, 0.0)).1 += t.area;
    }
    let (axis, _) = area
        .values()
        .map(|&(n, a)| (n, a + area.get(&key(scale(n, -1.0))).map_or(0.0, |x| x.1)))
        .max_by(|a, b| a.1.total_cmp(&b.1))?;
    let count = |n: V3| {
        let up: Vec<usize> = (0..tris.len()).filter(|&i| dot(tris[i].normal, n) > 1.0 - PARALLEL).collect();
        levels(&tris, &up, n).len()
    };
    let flip = scale(axis, -1.0);
    let (a, b) = (count(axis), count(flip));
    let upward = |n: V3| (n[2], n[1], n[0]);
    Some(if a > b || (a == b && upward(axis) >= upward(flip)) { axis } else { flip })
}

/// The 2-D frame Origin sees looking down `-n` at the part: x right, y up.
fn frame(n: V3) -> (V3, V3) {
    let a = if n[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
    let u = normalize(sub(a, scale(n, dot(a, n)))).unwrap_or([1.0, 0.0, 0.0]);
    (u, cross(n, u))
}

/// The closed boundary loops of a set of triangles, projected onto the frame.
fn boundary_loops(mesh: &Mesh, tris: &[Tri], members: &[usize], u: V3, v: V3) -> Vec<Vec<P2>> {
    // An edge used once by the set is on its boundary; it keeps the direction its triangle gives it.
    let mut used: HashMap<(u32, u32), (u32, (u32, u32))> = HashMap::new();
    for &i in members {
        let [a, b, c] = tris[i].idx;
        for (p, q) in [(a, b), (b, c), (c, a)] {
            let e = used.entry((p.min(q), p.max(q))).or_insert((0, (p, q)));
            e.0 += 1;
        }
    }
    let mut next: HashMap<u32, Vec<u32>> = HashMap::new();
    let mut edges = 0usize;
    for (count, (p, q)) in used.into_values() {
        if count == 1 {
            next.entry(p).or_default().push(q);
            edges += 1;
        }
    }
    let mut starts: Vec<u32> = next.keys().copied().collect();
    starts.sort_unstable();
    let mut loops = Vec::new();
    let mut walked = 0usize;
    for s in starts {
        while next.get(&s).is_some_and(|v| !v.is_empty()) {
            let mut ring = vec![s];
            let mut at = s;
            loop {
                let Some(to) = next.get_mut(&at).and_then(Vec::pop) else { break };
                walked += 1;
                if to == s {
                    break;
                }
                ring.push(to);
                at = to;
                if walked > edges {
                    break;
                }
            }
            let pts: Vec<P2> = ring
                .iter()
                .map(|&i| {
                    let p = mesh.positions[i as usize];
                    [dot(p, u), dot(p, v)]
                })
                .collect();
            let pts = simplify(pts);
            if pts.len() >= 3 && signed_area(&pts).abs() > 1e-6 {
                loops.push(pts);
            }
        }
    }
    loops
}

/// Drop points that lie on a straight line between their neighbours.
fn simplify(mut pts: Vec<P2>) -> Vec<P2> {
    let mut changed = true;
    while changed && pts.len() > 3 {
        changed = false;
        let mut out: Vec<P2> = Vec::with_capacity(pts.len());
        let n = pts.len();
        for i in 0..n {
            let prev = out.last().copied().unwrap_or(pts[(i + n - 1) % n]);
            let (p, q) = (pts[i], pts[(i + 1) % n]);
            let (a, b) = ([p[0] - prev[0], p[1] - prev[1]], [q[0] - p[0], q[1] - p[1]]);
            let (la, lb) = (a[0].hypot(a[1]), b[0].hypot(b[1]));
            let straight = la < 1e-9 || ((a[0] * b[1] - a[1] * b[0]).abs() <= 1e-9 * la * lb && a[0] * b[0] + a[1] * b[1] > 0.0);
            if straight && n - (i - out.len()) > 3 {
                changed = true;
            } else {
                out.push(p);
            }
        }
        pts = out;
    }
    pts
}

pub fn signed_area(p: &[P2]) -> f64 {
    let n = p.len();
    (0..n).map(|i| p[i][0] * p[(i + 1) % n][1] - p[(i + 1) % n][0] * p[i][1]).sum::<f64>() / 2.0
}

enum Where {
    In,
    Out,
    On,
}

fn locate(poly: &[P2], pt: P2) -> Where {
    let n = poly.len();
    let mut inside = false;
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l2 = dx * dx + dy * dy;
        let t = if l2 > 0.0 { (((pt[0] - a[0]) * dx + (pt[1] - a[1]) * dy) / l2).clamp(0.0, 1.0) } else { 0.0 };
        if (a[0] + t * dx - pt[0]).hypot(a[1] + t * dy - pt[1]) < 1e-6 {
            return Where::On;
        }
        if (a[1] > pt[1]) != (b[1] > pt[1]) && pt[0] < a[0] + (pt[1] - a[1]) / dy * dx {
            inside = !inside;
        }
    }
    if inside { Where::In } else { Where::Out }
}

/// How many of the other loops each loop lies inside: even is an outer boundary, odd a hole.
fn nesting(loops: &[Vec<P2>]) -> Vec<usize> {
    let areas: Vec<f64> = loops.iter().map(|l| signed_area(l).abs()).collect();
    (0..loops.len())
        .map(|i| {
            (0..loops.len())
                .filter(|&j| j != i && areas[j] > areas[i])
                .filter(|&j| {
                    // The first vertex of loop i that isn't on loop j's boundary decides.
                    loops[i].iter().find_map(|&p| match locate(&loops[j], p) {
                        Where::In => Some(true),
                        Where::Out => Some(false),
                        Where::On => None,
                    }) == Some(true)
                })
                .count()
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum CutType {
    Outside,
    Inside,
    Pocket,
}

#[derive(Debug)]
pub struct Cut {
    pub kind: CutType,
    /// mm below the top of the part.
    pub depth: f64,
    /// Closed loops in mm, x right and y up as seen from the cutter; a pocket's are even-odd.
    pub loops: Vec<Vec<P2>>,
}

#[derive(Debug)]
pub struct Part {
    pub thickness: f64,
    pub cuts: Vec<Cut>,
    pub warnings: Vec<String>,
}

/// The cuts that make `mesh` from stock as thick as the part, cutting along `-n`.
/// `top` is the top's height along `n` (default: the highest flat area facing the cutter).
/// `extend`: cut each pocket through the deeper pockets and holes it meets (see [`extend_pockets`]).
pub fn part(mesh: &Mesh, n: V3, top: Option<f64>, pockets: bool, extend: bool) -> Result<Part, String> {
    let n = normalize(n).ok_or("the cutting direction is not a direction")?;
    let tris = triangles(mesh);
    if tris.is_empty() {
        return Err("the body has no surface".into());
    }
    let (u, v) = frame(n);
    let total: f64 = tris.iter().map(|t| t.area).sum();
    let (mut up, mut down, mut sloped) = (Vec::new(), Vec::new(), 0.0);
    for (i, t) in tris.iter().enumerate() {
        let d = dot(t.normal, n);
        if d > 1.0 - PARALLEL {
            up.push(i);
        } else if d < -(1.0 - PARALLEL) {
            down.push(i);
        } else if d > 1e-3 {
            sloped += t.area;
        }
    }
    let up = levels(&tris, &up, n);
    let down = levels(&tris, &down, n);
    let top = match top {
        Some(h) => h,
        None => up.iter().map(|l| l.height).fold(f64::NAN, f64::max),
    };
    if !top.is_finite() {
        return Err("no flat face points at the cutting side".into());
    }
    let mut warnings = Vec::new();
    let above = up.iter().filter(|l| l.height > top + LEVEL).count();
    if above > 0 {
        warnings.push(format!("{above} flat area(s) stand above the chosen face and were left out"));
    }

    let (bottom, outline_from_top) = match down.iter().filter(|l| l.height < top - LEVEL).max_by(|a, b| a.area.total_cmp(&b.area)) {
        Some(b) => (b, false),
        None => {
            warnings.push("the part has no flat underside; its outline is taken from the top face".into());
            let t = up.iter().filter(|l| (l.height - top).abs() <= LEVEL).max_by(|a, b| a.area.total_cmp(&b.area));
            (t.ok_or("no flat face points at the cutting side")?, true)
        }
    };
    let lowest = mesh.positions.iter().map(|&p| dot(p, n)).fold(f64::INFINITY, f64::min);
    let thickness = if outline_from_top { top - lowest } else { top - bottom.height };
    if !(thickness > LEVEL) {
        return Err("the part has no thickness along the cutting direction".into());
    }
    let skipped_down = down.iter().filter(|l| !std::ptr::eq(*l, bottom) && l.area > total * 1e-4).count();
    if skipped_down > 0 {
        warnings.push(format!(
            "{skipped_down} flat area(s) face away from the cutter (steps or recesses on the underside) and can't be cut from this side"
        ));
    }
    if sloped > total * 1e-3 {
        warnings.push("sloped or curved surfaces facing the cutter (chamfers, fillets, domes) are not flat cuts and were left out".into());
    }

    let mut cuts = Vec::new();
    let loops = boundary_loops(mesh, &tris, &bottom.tris, u, v);
    let depth = nesting(&loops);
    for (l, d) in loops.into_iter().zip(depth) {
        let kind = if d % 2 == 0 { CutType::Outside } else { CutType::Inside };
        cuts.push(Cut { kind, depth: thickness, loops: vec![l] });
    }
    if pockets && !outline_from_top {
        let mut floors: Vec<(f64, Vec<Vec<P2>>)> = up
            .iter()
            .filter(|l| l.height < top - LEVEL && l.height > bottom.height + LEVEL)
            .map(|l| (top - l.height, boundary_loops(mesh, &tris, &l.tris, u, v)))
            .filter(|f| !f.1.is_empty())
            .collect();
        if extend && floors.len() + cuts.len() > 2 {
            let holes: Vec<Vec<P2>> = cuts.iter().filter(|c| c.kind == CutType::Inside).flat_map(|c| c.loops.clone()).collect();
            floors = extend_pockets(&floors, &holes);
        }
        for (depth, loops) in floors {
            cuts.push(Cut { kind: CutType::Pocket, depth, loops });
        }
    }
    if !cuts.iter().any(|c| c.kind == CutType::Outside) {
        return Err("no closed outline was found".into());
    }
    // Outlines first, then pockets shallow to deep, then holes, so each shows over the one before.
    let rank = |k: CutType| match k {
        CutType::Outside => 0,
        CutType::Pocket => 1,
        CutType::Inside => 2,
    };
    cuts.sort_by(|a, b| rank(a.kind).cmp(&rank(b.kind)).then(a.depth.total_cmp(&b.depth)));
    Ok(Part { thickness, cuts, warnings })
}

type Shapes = Vec<Vec<Vec<P2>>>;

fn shapes_area(s: &Shapes) -> f64 {
    s.iter().flatten().map(|c| signed_area(c)).sum::<f64>().abs()
}

/// Each pocket widened to everything cut at least as deep beneath it.
///
/// A pocket floor ends where a deeper pocket or a through hole starts, so on its own it is a
/// shape with inside corners along that edge: a round bit leaves material in them, and the deeper
/// cut, which stops at the same edge, never removes it (the classic cross-halving problem: two
/// slots of different depths crossing). Cutting each pocket's whole opening at its own depth,
/// running over the deeper cuts it meets, leaves only the corners the part really has.
/// A pocket keeps only the deeper areas connected to its own floor, so unrelated pockets and
/// holes elsewhere are not cut twice.
fn extend_pockets(floors: &[(f64, Vec<Vec<P2>>)], holes: &[Vec<P2>]) -> Vec<(f64, Vec<Vec<P2>>)> {
    // Faces meeting along an edge can disagree in the last bits of a coordinate there; on a common
    // 10 nm grid they meet exactly, so the union joins them instead of leaving a hairline between.
    let snap = |loops: &[Vec<P2>]| -> Vec<Vec<P2>> {
        loops.iter().map(|l| l.iter().map(|p| p.map(|c| (c * 1e5).round() / 1e5)).collect()).collect()
    };
    let regions: Vec<Shapes> = floors.iter().map(|(_, loops)| snap(loops).simplify_shape(FillRule::EvenOdd)).collect();
    let holes: Shapes = snap(holes).simplify_shape(FillRule::EvenOdd);
    floors
        .iter()
        .enumerate()
        .map(|(i, (depth, _))| {
            let mut all: Shapes = holes.clone();
            for (j, r) in regions.iter().enumerate() {
                if floors[j].0 >= *depth - LEVEL {
                    all.extend(r.iter().cloned());
                }
            }
            let union: Shapes = all.simplify_shape(FillRule::NonZero);
            let own = &regions[i];
            let keep: Vec<Vec<P2>> = union
                .into_iter()
                .filter(|shape| shapes_area(&shape.overlay(own, OverlayRule::Intersect, FillRule::NonZero)) > 1e-6)
                .flatten()
                .map(simplify)
                .collect();
            (*depth, if keep.is_empty() { floors[i].1.clone() } else { keep })
        })
        .collect()
}
