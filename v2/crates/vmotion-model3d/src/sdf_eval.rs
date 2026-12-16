//! Deterministic analytic SDF primitive, boolean, domain-warp, gradient, and auto-bounds evaluators.

use crate::schema::{Axis3D, SdfNode, sanitize_finite};
use glam::{EulerRot, Quat, Vec2, Vec3};
use std::f32::consts::TAU;

/// Evaluate a declarative `SdfNode` tree at world/local point `p` (`< 0` inside solid, `> 0` outside).
pub fn eval_sdf(node: &SdfNode, p: Vec3) -> f32 {
    match node {
        SdfNode::Sphere { radius, center } => {
            let r = sanitize_finite(*radius, 0.5).abs().max(1e-4);
            (p - Vec3::from(*center)).length() - r
        }
        SdfNode::RoundBox {
            half,
            radius,
            center,
        } => {
            let h = Vec3::new(
                sanitize_finite(half[0], 0.5).abs().max(1e-4),
                sanitize_finite(half[1], 0.5).abs().max(1e-4),
                sanitize_finite(half[2], 0.5).abs().max(1e-4),
            );
            let r = sanitize_finite(*radius, 0.0).clamp(0.0, h.min_element() * 0.98);
            let q = (p - Vec3::from(*center)).abs() - (h - Vec3::splat(r));
            q.max(Vec3::ZERO).length() + q.max_element().min(0.0) - r
        }
        SdfNode::Capsule { a, b, radius } => {
            let va = Vec3::from(*a);
            let vb = Vec3::from(*b);
            let r = sanitize_finite(*radius, 0.1).abs().max(1e-4);
            let pa = p - va;
            let ba = vb - va;
            let denom = ba.length_squared();
            let h = if denom > 1e-8 {
                (pa.dot(ba) / denom).clamp(0.0, 1.0)
            } else {
                0.0
            };
            (pa - ba * h).length() - r
        }
        SdfNode::Torus {
            major,
            minor,
            center,
        } => {
            let q_p = p - Vec3::from(*center);
            let maj = sanitize_finite(*major, 0.5).abs().max(1e-4);
            let min = sanitize_finite(*minor, 0.15).abs().max(1e-4);
            Vec2::new(Vec2::new(q_p.x, q_p.z).length() - maj, q_p.y).length() - min
        }
        SdfNode::Cylinder {
            radius,
            height,
            center,
        } => {
            let q_p = p - Vec3::from(*center);
            let r = sanitize_finite(*radius, 0.3).abs().max(1e-4);
            let hh = sanitize_finite(*height, 1.0).abs().max(1e-4) * 0.5;
            let d = Vec2::new(Vec2::new(q_p.x, q_p.z).length() - r, q_p.y.abs() - hh);
            d.x.max(d.y).min(0.0) + d.max(Vec2::ZERO).length()
        }
        SdfNode::Cone {
            radius,
            height,
            center,
        } => {
            let q_p = p - Vec3::from(*center);
            let r1 = sanitize_finite(*radius, 0.4).abs().max(1e-4);
            let hh = sanitize_finite(*height, 1.0).abs().max(1e-4) * 0.5;
            let q = Vec2::new(Vec2::new(q_p.x, q_p.z).length(), q_p.y);
            let k1 = Vec2::new(0.0, hh);
            let k2 = Vec2::new(-r1, 2.0 * hh);
            let ca = Vec2::new(
                q.x - q.x.min(if q.y < 0.0 { r1 } else { 0.0 }),
                q.y.abs() - hh,
            );
            let cb = q - k1 + k2 * ((k1 - q).dot(k2) / k2.length_squared().max(1e-8)).clamp(0.0, 1.0);
            let s = if cb.x < 0.0 && ca.y < 0.0 { -1.0 } else { 1.0 };
            s * ca.length_squared().min(cb.length_squared()).sqrt()
        }
        SdfNode::Prism {
            sides,
            radius,
            height,
            center,
        } => {
            let q_p = p - Vec3::from(*center);
            let n = (*sides).clamp(3, 16) as f32;
            let r = sanitize_finite(*radius, 0.4).abs().max(1e-4);
            let hh = sanitize_finite(*height, 1.0).abs().max(1e-4) * 0.5;
            let an = TAU / n;
            let half_an = an * 0.5;
            let rad_xz = Vec2::new(q_p.x, q_p.z).length();
            let a = (q_p.z.atan2(q_p.x) + half_an).rem_euclid(an) - half_an;
            let apothem = r * half_an.cos();
            let half_edge = r * half_an.sin();
            let px = rad_xz * a.cos();
            let py = (rad_xz * a.sin()).abs();
            let d2 = if px < apothem && py <= half_edge {
                px - apothem
            } else {
                Vec2::new(px - apothem, (py - half_edge).max(0.0)).length()
            };
            let dy = q_p.y.abs() - hh;
            d2.max(dy).min(0.0) + Vec2::new(d2.max(0.0), dy.max(0.0)).length()
        }
        SdfNode::Ellipsoid { radii, center } => {
            let q_p = p - Vec3::from(*center);
            let r = Vec3::new(
                sanitize_finite(radii[0], 0.5).abs().max(1e-4),
                sanitize_finite(radii[1], 0.5).abs().max(1e-4),
                sanitize_finite(radii[2], 0.5).abs().max(1e-4),
            );
            let k0 = (q_p / r).length();
            if k0 < 1e-6 {
                return -r.min_element();
            }
            let k1 = (q_p / (r * r)).length();
            k0 * (k0 - 1.0) / k1.max(1e-6)
        }
        SdfNode::Union { children } => children.iter().fold(f32::INFINITY, |d, c| d.min(eval_sdf(c, p))),
        SdfNode::Subtract { children } => children
            .split_first()
            .map(|(f, rest)| rest.iter().fold(eval_sdf(f, p), |d, c| d.max(-eval_sdf(c, p))))
            .unwrap_or(f32::INFINITY),
        SdfNode::Intersect { children } => children
            .split_first()
            .map(|(f, rest)| rest.iter().fold(eval_sdf(f, p), |d, c| d.max(eval_sdf(c, p))))
            .unwrap_or(f32::INFINITY),
        SdfNode::SmoothUnion { k, children } => {
            let k = sanitize_finite(*k, 0.05).abs();
            children
                .split_first()
                .map(|(f, rest)| rest.iter().fold(eval_sdf(f, p), |d, c| smin(d, eval_sdf(c, p), k)))
                .unwrap_or(f32::INFINITY)
        }
        SdfNode::SmoothSubtract { k, children } => {
            let k = sanitize_finite(*k, 0.05).abs();
            children
                .split_first()
                .map(|(f, rest)| rest.iter().fold(eval_sdf(f, p), |d, c| smax(d, -eval_sdf(c, p), k)))
                .unwrap_or(f32::INFINITY)
        }
        SdfNode::SmoothIntersect { k, children } => {
            let k = sanitize_finite(*k, 0.05).abs();
            children
                .split_first()
                .map(|(f, rest)| rest.iter().fold(eval_sdf(f, p), |d, c| smax(d, eval_sdf(c, p), k)))
                .unwrap_or(f32::INFINITY)
        }
        SdfNode::Transform {
            translate,
            rotate,
            scale,
            child,
        } => {
            let q_rot = Quat::from_euler(
                EulerRot::XYZ,
                sanitize_finite(rotate[0], 0.0),
                sanitize_finite(rotate[1], 0.0),
                sanitize_finite(rotate[2], 0.0),
            );
            let sc = scale.to_vec3();
            let local = (q_rot.inverse() * (p - Vec3::from(*translate))) / sc;
            eval_sdf(child, local) * sc.min_element()
        }
        SdfNode::Translate { offset, child } => eval_sdf(child, p - Vec3::from(*offset)),
        SdfNode::Rotate { euler, child } => {
            let q_rot = Quat::from_euler(
                EulerRot::XYZ,
                sanitize_finite(euler[0], 0.0),
                sanitize_finite(euler[1], 0.0),
                sanitize_finite(euler[2], 0.0),
            );
            eval_sdf(child, q_rot.inverse() * p)
        }
        SdfNode::Scale { factor, child } => {
            let sc = factor.to_vec3();
            eval_sdf(child, p / sc) * sc.min_element()
        }
        SdfNode::Mirror { axis, child } => {
            let mp = match axis {
                Axis3D::X => Vec3::new(p.x.abs(), p.y, p.z),
                Axis3D::Y => Vec3::new(p.x, p.y.abs(), p.z),
                Axis3D::Z => Vec3::new(p.x, p.y, p.z.abs()),
            };
            eval_sdf(child, mp)
        }
        SdfNode::PolarRepeat { count, axis, child } => {
            let sector = TAU / (*count).clamp(2, 64) as f32;
            let rp = match axis {
                Axis3D::Y => {
                    let r = Vec2::new(p.x, p.z).length();
                    let a = (p.z.atan2(p.x) + sector * 0.5).rem_euclid(sector) - sector * 0.5;
                    Vec3::new(r * a.cos(), p.y, r * a.sin())
                }
                Axis3D::X => {
                    let r = Vec2::new(p.y, p.z).length();
                    let a = (p.z.atan2(p.y) + sector * 0.5).rem_euclid(sector) - sector * 0.5;
                    Vec3::new(p.x, r * a.cos(), r * a.sin())
                }
                Axis3D::Z => {
                    let r = Vec2::new(p.x, p.y).length();
                    let a = (p.y.atan2(p.x) + sector * 0.5).rem_euclid(sector) - sector * 0.5;
                    Vec3::new(r * a.cos(), r * a.sin(), p.z)
                }
            };
            eval_sdf(child, rp)
        }
        SdfNode::Twist {
            strength,
            axis,
            child,
        } => {
            let k = sanitize_finite(*strength, 0.0);
            let tp = match axis {
                Axis3D::Y => {
                    let (s, c) = (k * p.y).sin_cos();
                    Vec3::new(c * p.x - s * p.z, p.y, s * p.x + c * p.z)
                }
                Axis3D::X => {
                    let (s, c) = (k * p.x).sin_cos();
                    Vec3::new(p.x, c * p.y - s * p.z, s * p.y + c * p.z)
                }
                Axis3D::Z => {
                    let (s, c) = (k * p.z).sin_cos();
                    Vec3::new(c * p.x - s * p.y, s * p.x + c * p.y, p.z)
                }
            };
            eval_sdf(child, tp) * 0.75
        }
        SdfNode::Bend {
            strength,
            axis,
            child,
        } => {
            let k = sanitize_finite(*strength, 0.0);
            let bp = match axis {
                Axis3D::Y => {
                    let (s, c) = (k * p.y).sin_cos();
                    Vec3::new(c * p.x - s * p.y, s * p.x + c * p.y, p.z)
                }
                Axis3D::X => {
                    let (s, c) = (k * p.x).sin_cos();
                    Vec3::new(c * p.x - s * p.y, s * p.x + c * p.y, p.z)
                }
                Axis3D::Z => {
                    let (s, c) = (k * p.z).sin_cos();
                    Vec3::new(p.x, c * p.y - s * p.z, s * p.y + c * p.z)
                }
            };
            eval_sdf(child, bp) * 0.75
        }
        SdfNode::OnionShell { thickness, child } => {
            eval_sdf(child, p).abs() - sanitize_finite(*thickness, 0.04).abs().max(1e-4)
        }
        SdfNode::FbmDisplace {
            amplitude,
            frequency,
            octaves,
            seed,
            child,
        } => {
            let amp = sanitize_finite(*amplitude, 0.02);
            let freq = sanitize_finite(*frequency, 4.0).abs().max(0.01);
            let disp = fbm_3d(p * freq, (*octaves).clamp(1, 5), *seed) * amp;
            (eval_sdf(child, p) + disp) * 0.8
        }
    }
}

/// Evaluate analytic central-difference unit gradient normal of an `SdfNode` at `p`.
#[inline]
pub fn eval_sdf_normal(node: &SdfNode, p: Vec3, eps: f32) -> Vec3 {
    let e = eps.max(1e-4);
    let gx = eval_sdf(node, p + Vec3::new(e, 0.0, 0.0)) - eval_sdf(node, p - Vec3::new(e, 0.0, 0.0));
    let gy = eval_sdf(node, p + Vec3::new(0.0, e, 0.0)) - eval_sdf(node, p - Vec3::new(0.0, e, 0.0));
    let gz = eval_sdf(node, p + Vec3::new(0.0, 0.0, e)) - eval_sdf(node, p - Vec3::new(0.0, 0.0, e));
    let n = Vec3::new(gx, gy, gz).normalize_or_zero();
    if n.length_squared() > 0.25 { n } else { Vec3::Y }
}

/// Conservatively estimate axis-aligned bounding box `[min, max]` enclosing an `SdfNode`.
pub fn estimate_sdf_bounds(node: &SdfNode) -> (Vec3, Vec3) {
    let (bmin, bmax) = estimate_raw_bounds(node);
    let pad = Vec3::splat(((bmax - bmin).max_element() * 0.12).clamp(0.08, 0.4));
    (bmin - pad, bmax + pad)
}

fn estimate_raw_bounds(node: &SdfNode) -> (Vec3, Vec3) {
    match node {
        SdfNode::Sphere { radius, center } => {
            let c = Vec3::from(*center);
            let r = Vec3::splat(sanitize_finite(*radius, 0.5).abs().max(0.05));
            (c - r, c + r)
        }
        SdfNode::RoundBox { half, center, .. } => {
            let c = Vec3::from(*center);
            let h = Vec3::from(*half).abs().max(Vec3::splat(0.05));
            (c - h, c + h)
        }
        SdfNode::Capsule { a, b, radius } => {
            let (va, vb) = (Vec3::from(*a), Vec3::from(*b));
            let r = Vec3::splat(sanitize_finite(*radius, 0.1).abs().max(0.02));
            (va.min(vb) - r, va.max(vb) + r)
        }
        SdfNode::Torus {
            major,
            minor,
            center,
        } => {
            let c = Vec3::from(*center);
            let rxz = sanitize_finite(*major, 0.5).abs() + sanitize_finite(*minor, 0.15).abs();
            let ry = sanitize_finite(*minor, 0.15).abs().max(0.05);
            (c - Vec3::new(rxz, ry, rxz), c + Vec3::new(rxz, ry, rxz))
        }
        SdfNode::Cone {
            radius,
            height,
            center,
        }
        | SdfNode::Cylinder {
            radius,
            height,
            center,
        }
        | SdfNode::Prism {
            radius,
            height,
            center,
            ..
        } => {
            let c = Vec3::from(*center);
            let r = sanitize_finite(*radius, 0.4).abs().max(0.05);
            let hh = sanitize_finite(*height, 1.0).abs().max(0.05) * 0.5;
            (c - Vec3::new(r, hh, r), c + Vec3::new(r, hh, r))
        }
        SdfNode::Ellipsoid { radii, center } => {
            let c = Vec3::from(*center);
            let r = Vec3::from(*radii).abs().max(Vec3::splat(0.05));
            (c - r, c + r)
        }
        SdfNode::Union { children } | SdfNode::SmoothUnion { children, .. } => {
            let mut bmin = Vec3::splat(f32::INFINITY);
            let mut bmax = Vec3::splat(f32::NEG_INFINITY);
            for ch in children {
                let (mn, mx) = estimate_raw_bounds(ch);
                bmin = bmin.min(mn);
                bmax = bmax.max(mx);
            }
            if !bmin.is_finite() {
                (Vec3::splat(-1.0), Vec3::splat(1.0))
            } else {
                let extra = match node {
                    SdfNode::SmoothUnion { k, .. } => Vec3::splat(k.abs() * 0.5),
                    _ => Vec3::ZERO,
                };
                (bmin - extra, bmax + extra)
            }
        }
        SdfNode::Subtract { children }
        | SdfNode::SmoothSubtract { children, .. }
        | SdfNode::Intersect { children }
        | SdfNode::SmoothIntersect { children, .. } => children
            .first()
            .map(estimate_raw_bounds)
            .unwrap_or((Vec3::splat(-1.0), Vec3::splat(1.0))),
        SdfNode::Transform {
            translate,
            scale,
            child,
            ..
        } => {
            let (mn, mx) = estimate_raw_bounds(child);
            let sc = scale.to_vec3();
            let rad = (mx - mn).length() * 0.5 * sc.max_element();
            let mid = (mn + mx) * 0.5 * sc + Vec3::from(*translate);
            (mid - Vec3::splat(rad), mid + Vec3::splat(rad))
        }
        SdfNode::Translate { offset, child } => {
            let (mn, mx) = estimate_raw_bounds(child);
            let o = Vec3::from(*offset);
            (mn + o, mx + o)
        }
        SdfNode::Rotate { child, .. } => {
            let (mn, mx) = estimate_raw_bounds(child);
            let rad = (mx - mn).length() * 0.5;
            let mid = (mn + mx) * 0.5;
            (mid - Vec3::splat(rad), mid + Vec3::splat(rad))
        }
        SdfNode::Scale { factor, child } => {
            let (mn, mx) = estimate_raw_bounds(child);
            let sc = factor.to_vec3();
            (mn * sc, mx * sc)
        }
        SdfNode::Mirror { axis, child } => {
            let (mn, mx) = estimate_raw_bounds(child);
            match axis {
                Axis3D::X => {
                    let e = mn.x.abs().max(mx.x.abs());
                    (Vec3::new(-e, mn.y, mn.z), Vec3::new(e, mx.y, mx.z))
                }
                Axis3D::Y => {
                    let e = mn.y.abs().max(mx.y.abs());
                    (Vec3::new(mn.x, -e, mn.z), Vec3::new(mx.x, e, mx.z))
                }
                Axis3D::Z => {
                    let e = mn.z.abs().max(mx.z.abs());
                    (Vec3::new(mn.x, mn.y, -e), Vec3::new(mx.x, mx.y, e))
                }
            }
        }
        SdfNode::PolarRepeat { axis, child, .. } => {
            let (mn, mx) = estimate_raw_bounds(child);
            match axis {
                Axis3D::Y => {
                    let r = mn.x.abs().max(mx.x.abs()).hypot(mn.z.abs().max(mx.z.abs()));
                    (Vec3::new(-r, mn.y, -r), Vec3::new(r, mx.y, r))
                }
                Axis3D::X => {
                    let r = mn.y.abs().max(mx.y.abs()).hypot(mn.z.abs().max(mx.z.abs()));
                    (Vec3::new(mn.x, -r, -r), Vec3::new(mx.x, r, r))
                }
                Axis3D::Z => {
                    let r = mn.x.abs().max(mx.x.abs()).hypot(mn.y.abs().max(mx.y.abs()));
                    (Vec3::new(-r, -r, mn.z), Vec3::new(r, r, mx.z))
                }
            }
        }
        SdfNode::Twist { child, .. } | SdfNode::Bend { child, .. } => {
            let (mn, mx) = estimate_raw_bounds(child);
            let rad = (mx - mn).length() * 0.65;
            let mid = (mn + mx) * 0.5;
            (mid - Vec3::splat(rad), mid + Vec3::splat(rad))
        }
        SdfNode::OnionShell { thickness, child } => {
            let (mn, mx) = estimate_raw_bounds(child);
            let t = Vec3::splat(thickness.abs() + 0.02);
            (mn - t, mx + t)
        }
        SdfNode::FbmDisplace {
            amplitude, child, ..
        } => {
            let (mn, mx) = estimate_raw_bounds(child);
            let a = Vec3::splat(amplitude.abs() + 0.02);
            (mn - a, mx + a)
        }
    }
}

#[inline]
fn smin(a: f32, b: f32, k: f32) -> f32 {
    if k <= 1e-5 {
        return a.min(b);
    }
    let h = (0.5 + 0.5 * (b - a) / k).clamp(0.0, 1.0);
    b * (1.0 - h) + a * h - k * h * (1.0 - h)
}

#[inline]
fn smax(a: f32, b: f32, k: f32) -> f32 {
    -smin(-a, -b, k)
}

fn hash3(ix: i32, iy: i32, iz: i32, seed: u32) -> f32 {
    let mut n = (ix.wrapping_mul(374_761_393))
        .wrapping_add(iy.wrapping_mul(668_265_263))
        .wrapping_add(iz.wrapping_mul(2_147_483_647))
        .wrapping_add((seed as i32).wrapping_mul(1_442_695_041)) as u32;
    n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
    ((n ^ (n >> 16)) & 0x00ff_ffff) as f32 / 16_777_215.0
}

fn value_noise_3d(p: Vec3, seed: u32) -> f32 {
    let (ix, iy, iz) = (p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32);
    let (fx, fy, fz) = (p.x - ix as f32, p.y - iy as f32, p.z - iz as f32);
    let ux = fx * fx * (3.0 - 2.0 * fx);
    let uy = fy * fy * (3.0 - 2.0 * fy);
    let uz = fz * fz * (3.0 - 2.0 * fz);

    let c000 = hash3(ix, iy, iz, seed);
    let c100 = hash3(ix + 1, iy, iz, seed);
    let c010 = hash3(ix, iy + 1, iz, seed);
    let c110 = hash3(ix + 1, iy + 1, iz, seed);
    let c001 = hash3(ix, iy, iz + 1, seed);
    let c101 = hash3(ix + 1, iy, iz + 1, seed);
    let c011 = hash3(ix, iy + 1, iz + 1, seed);
    let c111 = hash3(ix + 1, iy + 1, iz + 1, seed);

    let x00 = c000 + (c100 - c000) * ux;
    let x10 = c010 + (c110 - c010) * ux;
    let x01 = c001 + (c101 - c001) * ux;
    let x11 = c011 + (c111 - c011) * ux;
    let y0 = x00 + (x10 - x00) * uy;
    let y1 = x01 + (x11 - x01) * uy;
    (y0 + (y1 - y0) * uz) * 2.0 - 1.0
}

fn fbm_3d(p: Vec3, octaves: u32, seed: u32) -> f32 {
    let mut sum = 0.0f32;
    let mut amp = 0.5f32;
    let mut freq = 1.0f32;
    for oct in 0..octaves {
        sum += value_noise_3d(p * freq, seed.wrapping_add(oct * 101)) * amp;
        freq *= 2.03;
        amp *= 0.5;
    }
    sum
}
