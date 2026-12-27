use super::*;

/// Resolve a pair of render-pass timestamps per submission. We reuse the query
/// slots in queue order, and map the whole sample array only after the trial.
pub(super) struct Timings {
    pub queries: QuerySet,
    resolved: Buffer,
    samples: Buffer,
    period_ns: f64,
}

impl Timings {
    pub fn new(scene: &Scene, count: u32) -> Self {
        let d = &scene.device;
        Self {
            queries: d.create_query_set(&QuerySetDescriptor {
                label: Some("S1 pass boundaries"),
                ty: QueryType::Timestamp,
                count: 2,
            }),
            resolved: d.create_buffer(&BufferDescriptor {
                label: None,
                size: 16,
                usage: BufferUsages::QUERY_RESOLVE | BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            }),
            samples: scene.staging(16 * u64::from(count)),
            period_ns: f64::from(scene.queue.get_timestamp_period()),
        }
    }

    pub fn resolve(&self, encoder: &mut CommandEncoder, tick: u32) {
        encoder.resolve_query_set(&self.queries, 0..2, &self.resolved, 0);
        encoder.copy_buffer_to_buffer(&self.resolved, 0, &self.samples, 16 * u64::from(tick), 16);
    }

    pub async fn ticks(&self, scene: &Scene) -> Vec<(u64, u64)> {
        scene.mapped(&self.samples).await;
        let bytes = self.samples.slice(..).get_mapped_range();
        let values = bytes
            .as_chunks::<16>()
            .0
            .iter()
            .map(|pair| {
                (
                    u64::from_le_bytes(pair[..8].try_into().unwrap()),
                    u64::from_le_bytes(pair[8..].try_into().unwrap()),
                )
            })
            .collect();
        drop(bytes);
        self.samples.unmap();
        values
    }
    pub fn durations(&self, start: &[(u64, u64)], end: &[(u64, u64)]) -> Vec<Option<f64>> {
        start
            .iter()
            .zip(end)
            .map(|(&(a, _), &(_, b))| {
                b.checked_sub(a)
                    .map(|dt| dt as f64 * self.period_ns / 1_000_000.)
            })
            .collect()
    }
}
