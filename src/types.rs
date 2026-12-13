use crate::geom::area;

#[derive(Debug, Clone)]
pub struct PieceType {
    pub id: String,
    pub qty: u32,
    pub verts: Vec<[f64; 2]>,
    pub radius: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct Instance {
    pub l: f64,
    pub w: f64,
    pub gap: f64,
    pub types: Vec<PieceType>,
}
impl Instance {
    pub fn set_area(&self) -> f64 {
        self.types
            .iter()
            .map(|p| {
                let a = p
                    .radius
                    .map_or_else(|| area(&p.verts), |r| std::f64::consts::PI * r * r);
                f64::from(p.qty) * a
            })
            .sum()
    }
    pub fn n_max(&self) -> usize {
        (self.l * self.w / self.set_area()).floor() as usize
    }
}

#[derive(Debug, Clone)]
pub struct Placement {
    pub type_idx: usize,
    pub set_id: u32,
    pub theta: f64,
    pub tx: f64,
    pub ty: f64,
}
#[derive(Debug, Clone, Default)]
pub struct Solution {
    pub placements: Vec<Placement>,
}
