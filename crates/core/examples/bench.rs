//! Native benchmark of evaluation for the 50-instance stress mix (design doc
//! section 7): the same instances as `tests/browser` stress page (25 group
//! fades, 25 looping fixtures), advanced at 60 fps without rendering.
//! Local only:
//!
//! ```sh
//! cargo run --release -p animate-core --example bench
//! ```

use std::hint::black_box;
use std::time::Instant;

use animate_core::{Instance, NodeId, load_json};

const INSTANCES: usize = 50;
const WARMUP_TICKS: usize = 200;
const MEASURED_TICKS: usize = 3000;
const DT: f32 = 1.0 / 60.0;
/// The strict per-frame budget for advance + render of 50 instances.
const BUDGET_MS: f64 = 4.0;

const FADES: &str = include_str!("../../../tests/browser/stress/fades.json");
const OTHERS: [(&str, &str); 4] = [
    (include_str!("../../../fixtures/button.json"), "idle"),
    (include_str!("../../../fixtures/transforms.json"), "spin"),
    (include_str!("../../../fixtures/paints.json"), "colors"),
    (include_str!("../../../fixtures/loop-modes.json"), "bounce"),
];

fn instance(json: &str, animation: &str) -> Instance {
    let doc = load_json(json).expect("bench content is valid");
    let artboard = doc.artboards[0].clone();
    let index = artboard
        .animations
        .iter()
        .position(|a| a.name == animation)
        .expect("animation exists");
    let mut instance = Instance::new(artboard);
    instance.set_animation(index);
    instance.play();
    instance
}

fn main() {
    let mut instances: Vec<Instance> = (0..INSTANCES)
        .map(|i| {
            let (json, animation) = if i % 2 == 0 {
                (FADES, "fade")
            } else {
                OTHERS[(i >> 1) % OTHERS.len()]
            };
            instance(json, animation)
        })
        .collect();

    let mut micros = Vec::with_capacity(MEASURED_TICKS);
    for tick in 0..WARMUP_TICKS + MEASURED_TICKS {
        let start = Instant::now();
        for instance in &mut instances {
            black_box(instance.advance(DT));
            black_box(instance.world_transform(NodeId(0)));
            instance.clear_redraw();
        }
        let elapsed = start.elapsed().as_secs_f64() * 1e6;
        if tick >= WARMUP_TICKS {
            micros.push(elapsed);
        }
    }

    micros.sort_by(f64::total_cmp);
    let at = |q: f64| micros[((q * micros.len() as f64) as usize).min(micros.len() - 1)];
    let (median, p95, max) = (at(0.5), at(0.95), at(1.0));
    println!(
        "evaluation, {INSTANCES} instances, {MEASURED_TICKS} ticks: \
         median {median:.1} µs, p95 {p95:.1} µs, max {max:.1} µs per tick"
    );
    println!(
        "share of the {BUDGET_MS} ms frame budget at p95: {:.2}%",
        p95 / (BUDGET_MS * 1000.0) * 100.0
    );
}
