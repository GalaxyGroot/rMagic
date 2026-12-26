// SPDX-License-Identifier: MIT
//! The vertical position of the CIF layers in the 3D view. Every layer has a default one,
//! worked out from what Magic knows of the layers: the plane each type is on and the types
//! each contact connects give the order diffusion, poly, metal 1, metal 2, ... Whatever
//! height the tech file gives (`render` lines, or `height` lines of its extract section)
//! replaces the default, layer by layer; the defaults of the others move to fit.

use std::collections::HashMap;

pub use rmg_sys::cif3d::{LayerInfo, TypeInfo};

/// Where a layer belongs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// Not a physical layer of the stack (implants, markers, pad openings).
    Other,
    Well,
    Diffusion,
    Poly,
    /// second poly, capacitor plates
    Poly2,
    /// 1 = the lowest
    Metal(usize),
    /// a contact or via, between the two
    Cut,
}

/// A layer's place: bottom and top.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub kind: Kind,
    pub z: (f32, f32),
    pub rgb: [u8; 3],
    /// from the tech file, not a default
    pub given: bool,
}

/// Microns per unit of the estimated stack (only the proportions matter: the view scales
/// the height to the cell).
const UNIT: f32 = 0.25;
/// Contacts and vias are drawn dark, as Magic's `render` lines do.
const CUT_RGB: [u8; 3] = [40, 40, 40];
const OTHER_RGB: [u8; 3] = [190, 190, 190];

fn slab(k: Kind) -> (f32, f32) {
    let (a, b) = match k {
        Kind::Well => (-2.0, -0.6),
        Kind::Diffusion => (-0.6, 0.0),
        Kind::Poly => (0.2, 0.7),
        Kind::Poly2 => (0.9, 1.3),
        Kind::Metal(n) => {
            let bottom = 2.0 + 1.8 * (n.max(1) - 1) as f32;
            (bottom, bottom + 0.8)
        }
        Kind::Cut | Kind::Other => (0.0, 0.1),
    };
    (a * UNIT, b * UNIT)
}

/// The kind of every type.
pub fn kinds(types: &[TypeInfo]) -> Vec<Kind> {
    // the planes on top of a contact are the metals, lowest first; poly and diffusion are
    // only ever under one
    let mut metals: Vec<i32> = types
        .iter()
        .filter(|t| t.contact)
        .filter_map(|t| {
            let planes = t
                .residues
                .iter()
                .filter_map(|&r| types.get(r))
                .map(|r| r.plane);
            let (lo, hi) = planes.fold((i32::MAX, i32::MIN), |(a, b), p| (a.min(p), b.max(p)));
            (hi > lo).then_some(hi)
        })
        .collect();
    metals.sort_unstable();
    metals.dedup();
    types
        .iter()
        .map(|t| {
            let n = t.name.to_ascii_lowercase();
            let has = |w: &[&str]| w.iter().any(|w| n.contains(w));
            if t.contact {
                Kind::Cut
            } else if let Ok(i) = metals.binary_search(&t.plane) {
                Kind::Metal(i + 1)
            } else if has(&["well"]) {
                Kind::Well
            } else if has(&[
                "block",
                "stop",
                "implant",
                "doping",
                "fill",
                "transistor",
                "fet",
            ]) {
                Kind::Other
            } else if has(&["poly2", "electrode", "cap"]) {
                Kind::Poly2
            } else if has(&["poly", "gate"]) {
                Kind::Poly
            } else if has(&["diff", "active", "tap"]) {
                Kind::Diffusion
            } else {
                Kind::Other
            }
        })
        .collect()
}

/// `height <types> <height> <thickness>` lines of the extract section, by type: the bottom
/// and top of each, microns. Types are named by any name of the types section.
pub fn extract_heights(tech: &str, types: &[TypeInfo]) -> HashMap<usize, (f32, f32)> {
    let mut names: HashMap<&str, usize> = HashMap::new();
    let mut out = HashMap::new();
    let mut section = "";
    for raw in tech.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        let w: Vec<&str> = line.split_whitespace().collect();
        match w.as_slice() {
            ["end"] => section = "",
            [s] if section.is_empty() => section = s,
            [_, list, ..] if section == "types" => {
                let all: Vec<&str> = list.split(',').collect();
                if let Some(i) = types.iter().position(|t| all.contains(&t.name.as_str())) {
                    names.extend(all.into_iter().map(|n| (n, i)));
                }
            }
            ["height", list, h, t] if section == "extract" => {
                if let (Ok(h), Ok(t)) = (h.parse::<f32>(), t.parse::<f32>()) {
                    for n in list.split(',') {
                        let n = n.trim_start_matches('*').split('/').next().unwrap_or("");
                        if let (Some(&i), true) = (names.get(n), t > 0.0) {
                            out.entry(i).or_insert((h, h + t));
                        }
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// The most frequent item, the first of them when several are.
fn most<T: Copy + PartialEq>(v: &[T]) -> Option<T> {
    let count = |x: T| v.iter().filter(|y| **y == x).count();
    let mut best: Option<(T, usize)> = None;
    for &x in v {
        let c = count(x);
        if best.is_none_or(|(_, b)| c > b) {
            best = Some((x, c));
        }
    }
    best.map(|(x, _)| x)
}

/// The heights of the types that make up the layers with a height of their own (`render`
/// lines): `given` returns a layer's bottom and top.
pub fn layer_heights(
    layers: &[LayerInfo],
    types: &[TypeInfo],
    given: impl Fn(&str) -> Option<(f32, f32)>,
) -> HashMap<usize, (f32, f32)> {
    let mut out = HashMap::new();
    for (l, p) in layers.iter().zip(places(layers, types, &HashMap::new())) {
        if let (Some(z), false) = (given(&l.name), l.temporary) {
            for &t in &l.types {
                if kinds(types).get(t) == Some(&p.kind) && p.kind != Kind::Cut {
                    out.entry(t).or_insert(z);
                }
            }
        }
    }
    out
}

/// Where each layer of a CIF style goes, in the order of `layers`. `known`: heights of
/// types ([`extract_heights`], [`layer_heights`]). CIF layers of the same name are one layer.
pub fn places(
    layers: &[LayerInfo],
    types: &[TypeInfo],
    known: &HashMap<usize, (f32, f32)>,
) -> Vec<Place> {
    let kinds = kinds(types);
    let kind = |t: usize| kinds.get(t).copied().unwrap_or(Kind::Other);
    // the defaults, moved to fit between the known heights
    let pairs: Vec<(f32, f32)> = known
        .iter()
        .filter(|(&t, _)| kind(t) != Kind::Other)
        .map(|(&t, z)| (slab(kind(t)).0, z.0))
        .collect();
    let place = fit(&pairs);
    let z_of = |t: usize| -> Option<(f32, f32)> {
        known.get(&t).copied().or_else(|| {
            let z = slab(kind(t));
            (kind(t) != Kind::Other).then(|| (place(z.0), place(z.1)))
        })
    };
    let top = layers
        .iter()
        .flat_map(|l| &l.types)
        .filter_map(|&t| z_of(t))
        .fold(0.0f32, |a, z| a.max(z.1));
    layers
        .iter()
        .map(|l| {
            let same = || layers.iter().filter(|o| o.name == l.name && !o.temporary);
            let of: Vec<usize> = same().flat_map(|o| o.types.iter().copied()).collect();
            let contacts: Vec<usize> = of
                .iter()
                .copied()
                .filter(|&t| kind(t) == Kind::Cut)
                .collect();
            let solid: Vec<usize> = of
                .iter()
                .copied()
                .filter(|&t| !matches!(kind(t), Kind::Cut | Kind::Other))
                .collect();
            // the layer of a contact's cuts has the contact, but not what it connects (its
            // metal layer has both)
            let connected = |t: usize| contacts.iter().any(|&c| types[c].residues.contains(&t));
            if !contacts.is_empty() && !solid.iter().any(|&t| connected(t)) {
                // from the top of the lower material to the bottom of the upper one
                let mut z: Option<(f32, f32)> = None;
                for c in &contacts {
                    let mut ends: Vec<(f32, f32)> =
                        types[*c].residues.iter().filter_map(|&r| z_of(r)).collect();
                    ends.sort_by(|a, b| a.0.total_cmp(&b.0));
                    if let [lo, .., hi] = ends.as_slice() {
                        let (a, b) = z.unwrap_or((lo.1, hi.0));
                        z = Some((a.min(lo.1), b.min(hi.0)));
                    }
                }
                if let Some((a, b)) = z {
                    return Place {
                        kind: Kind::Cut,
                        z: (a, b.max(a)),
                        rgb: CUT_RGB,
                        given: false,
                    };
                }
            }
            let k = most(&solid.iter().map(|&t| kind(t)).collect::<Vec<_>>());
            // the plain type before the special ones: metal1, not rmetal1; and one that
            // contacts connect: ndiffusion, not a generic diffusion
            let main = solid
                .iter()
                .copied()
                .filter(|&t| Some(kind(t)) == k)
                .min_by_key(|&t| (!known.contains_key(&t), !connected(t), types[t].name.len()));
            match (k, main.and_then(|t| Some((t, z_of(t)?)))) {
                (Some(kind), Some((t, z))) => Place {
                    kind,
                    z,
                    rgb: types[t].rgb.unwrap_or(OTHER_RGB),
                    given: known.contains_key(&t),
                },
                _ => Place {
                    kind: Kind::Other,
                    z: (top + 0.4 * UNIT, top + 0.5 * UNIT),
                    rgb: OTHER_RGB,
                    given: false,
                },
            }
        })
        .collect()
}

/// How to move the default heights so that they fit the known ones: `pairs` are the
/// (default, known) bottoms of the types with both.
fn fit(pairs: &[(f32, f32)]) -> impl Fn(f32) -> f32 {
    let by = |a: &&(f32, f32), b: &&(f32, f32)| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1));
    let zero = (0.0, 0.0);
    let lo = pairs.iter().min_by(by).copied().unwrap_or(zero);
    let hi = pairs.iter().max_by(by).copied().unwrap_or(zero);
    let k = (hi.1 - lo.1) / (hi.0 - lo.0);
    // one height only: the same proportions, moved
    let k = if k.is_finite() && k > 0.0 { k } else { 1.0 };
    move |z| lo.1 + (z - lo.0) * k
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(name: &str, plane: i32, residues: &[usize]) -> TypeInfo {
        TypeInfo {
            name: name.into(),
            plane,
            contact: !residues.is_empty(),
            residues: residues.to_vec(),
            rgb: Some([1, 2, 3]),
        }
    }
    fn l(name: &str, types: &[usize]) -> LayerInfo {
        LayerInfo {
            name: name.into(),
            types: types.to_vec(),
            temporary: false,
        }
    }
    fn types() -> Vec<TypeInfo> {
        vec![
            t("nwell", 1, &[]),
            t("ndiffusion", 3, &[]),
            t("polysilicon", 3, &[]),
            t("metal1", 4, &[]),
            t("metal2", 5, &[]),
            t("ndcontact", 3, &[1, 3]),
            t("polycontact", 3, &[2, 3]),
            t("m2contact", 4, &[3, 4]),
            t("nselect", 2, &[]),
            t("ntransistor", 3, &[]),
            t("pad", 5, &[]),
        ]
    }

    #[test]
    fn the_stack_follows_the_contacts() {
        let layers = [
            l("CWN", &[0]),
            l("CAA", &[1, 5, 9]),
            l("CPG", &[2, 6, 9]),
            l("CCA", &[5]),
            l("CCP", &[6]),
            l("CM1", &[3, 5, 6, 7]),
            l("CV1", &[7, 10]),
            l("CM2", &[4, 7, 10]),
            l("CSN", &[8]),
        ];
        let p = places(&layers, &types(), &HashMap::new());
        let z = |i: usize| p[i].z;
        assert!(z(0).1 <= z(1).0, "well under diffusion");
        assert!(z(1).1 <= z(2).0 && z(2).1 < z(5).0 && z(5).1 < z(7).0);
        // contacts fill exactly the gap between what they connect
        assert_eq!(z(3), (z(1).1, z(5).0));
        assert_eq!(z(4), (z(2).1, z(5).0));
        assert_eq!(z(6), (z(5).1, z(7).0));
        assert_eq!((p[7].kind, p[8].kind), (Kind::Metal(2), Kind::Other));
        assert!(p.iter().all(|p| p.z.1 > p.z.0));
    }

    #[test]
    fn heights_of_the_extract_section_come_first() {
        let tech = "types\n active ndiffusion,ndiff\n metal1 metal1,m1\n metal2 metal2,m2\nend\nextract\n style x\n height ndiff 0 0.1\n height *m1 1.5 0.5\n height m2/m2 3 1\nend\n";
        let types = types();
        let h = extract_heights(tech, &types);
        assert_eq!(h[&3], (1.5, 2.0));
        let p = places(&[l("CV1", &[7]), l("CM2", &[4, 7])], &types, &h);
        assert_eq!((p[0].z, p[1].z), ((2.0, 3.0), (3.0, 4.0)));
    }

    #[test]
    fn defaults_fit_between_given_heights() {
        // the file gives poly and metal 2 only
        let layers = [
            l("CAA", &[1]),
            l("CPG", &[2]),
            l("CCA", &[5]),
            l("CM1", &[3, 7]),
            l("CV1", &[7]),
            l("CM2", &[4, 7]),
        ];
        let types = types();
        let given = |n: &str| match n {
            "CPG" => Some((10.0, 11.0)),
            "CM2" => Some((20.0, 22.0)),
            _ => None,
        };
        let known = layer_heights(&layers, &types, given);
        let p = places(&layers, &types, &known);
        assert_eq!((p[1].z, p[5].z), ((10.0, 11.0), (20.0, 22.0)));
        assert_eq!((p[1].given, p[3].given), (true, false));
        assert!(p[0].z.1 <= 10.0, "diffusion below poly");
        assert!(p[3].z.0 > 11.0 && p[3].z.1 < 20.0, "metal 1 between them");
        assert_eq!(p[4].z, (p[3].z.1, 20.0));
        // no height, or only one: the same proportions
        assert_eq!(fit(&[])(3.0), 3.0);
        assert_eq!(fit(&[(1.0, 5.0)])(2.0), 6.0);
    }
}
