use crate::{
    Instance, PieceType, Solution,
    geom::{Point, rotate},
};
use serde::Deserialize;
use std::{collections::HashSet, fmt::Write, fs, path::Path};

#[derive(Deserialize)]
struct Input {
    #[serde(rename = "L")]
    l: f64,
    #[serde(rename = "W")]
    w: f64,
    pieces: Vec<Piece>,
}

#[derive(Deserialize)]
struct Piece {
    id: String,
    quantity: u32,
    vertices: Option<Vec<Point>>,
    // Accept 50 and 50.0 alike; the statement does not promise integers.
    radius: Option<f64>,
}

pub fn read_instance(path: impl AsRef<Path>) -> Result<Instance, String> {
    let path = path.as_ref();
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse_instance(&text).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn parse_instance(text: &str) -> Result<Instance, String> {
    let input: Input = serde_json::from_str(text).map_err(|e| format!("input JSON: {e}"))?;
    let positive = |x: f64| x.is_finite() && x > 0.;
    if !positive(input.l) || !positive(input.w) || input.pieces.is_empty() {
        return Err("expected positive dimensions and at least one piece type".into());
    }
    let mut ids = HashSet::new();
    let mut types = Vec::new();
    for p in input.pieces {
        if !ids.insert(p.id.clone()) || p.quantity == 0 {
            return Err(format!("{}: duplicate id or zero quantity", p.id));
        }
        let (verts, radius) = match (p.vertices, p.radius) {
            (Some(v), None) if (3..=2048).contains(&v.len()) && crate::geom::area(&v) > 0. => {
                (v, None)
            }
            (None, Some(r)) if positive(r) => (vec![], Some(r)),
            _ => {
                return Err(format!(
                    "{}: expected one positive-area polygon or positive radius",
                    p.id
                ));
            }
        };
        types.push(PieceType {
            id: p.id,
            qty: p.quantity,
            verts,
            radius,
        });
    }
    Ok(Instance {
        l: input.l,
        w: input.w,
        gap: 1.,
        types,
    })
}

/// Only this boundary converts solver poses to submitted coordinates.
pub fn emit(inst: &Instance, sol: &Solution) -> String {
    let mut out = String::from("{\"placements\":[");
    for (i, p) in sol.placements.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let t = &inst.types[p.type_idx];
        // Serializing a string and formatting into String are infallible.
        let id = serde_json::to_string(&t.id).expect("string serialization");
        let _ = write!(out, "{{\"set_id\":{},\"piece_id\":{id},", p.set_id);
        if t.radius.is_some() {
            let _ = write!(out, "\"center\":[{:.10},{:.10}]", p.tx, p.ty);
        } else {
            out.push_str("\"vertices\":[");
            let rot = p.theta.sin_cos();
            for (j, &v) in t.verts.iter().enumerate() {
                if j > 0 {
                    out.push(',');
                }
                let [x, y] = rotate(v, rot);
                let _ = write!(out, "[{:.10},{:.10}]", x + p.tx, y + p.ty);
            }
            out.push(']');
        }
        out.push('}');
    }
    out.push_str("]}");
    out
}
