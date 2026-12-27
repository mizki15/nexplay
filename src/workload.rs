use std::ops::Range;

/// Total instances and actual draw calls. The fixed scene reuses the 10k endpoints.
pub const CASES: [(u32, u32); 9] = [
    (1000, 1000),
    (1000, 1),
    (4000, 4000),
    (4000, 1),
    (10000, 10000),
    (10000, 1),
    (10000, 100),
    (10000, 1000),
    (10000, 4000),
];

pub(crate) struct Workload {
    pub objects: u32,
    pub side: u32,
    pub batches: Vec<Range<u32>>,
}

impl Workload {
    pub fn new(objects: u32, draws: u32) -> Self {
        assert!(
            CASES.contains(&(objects, draws))
                || (objects, draws) == (100, 100)
                || (objects == 10000 && (1..=1000).contains(&draws))
        );
        // Adjacent integer boundaries preserve order and distribute the remainder.
        let batches = (0..draws)
            .map(|i| i * objects / draws..(i + 1) * objects / draws)
            .collect();
        let side = (objects as f64).sqrt().ceil() as u32;
        Self {
            objects,
            side,
            batches,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn batches_cover_every_cube_once_in_order() {
        for (n, d) in CASES.into_iter().chain((1..=1000).map(|d| (10000, d))) {
            let load = Workload::new(n, d);
            assert_eq!(load.batches.len(), d as usize);
            assert!(load.batches.iter().all(|r| !r.is_empty()));
            assert!(load.batches.into_iter().flatten().eq(0..n));
            assert!(load.side * load.side >= n);
        }
    }
}
