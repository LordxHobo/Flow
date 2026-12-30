//! How long folders take: `cargo run --release -p flow-core --example speed -- <folder>...`
use flow_core::listing::{Order, arrange, read};
use std::time::Instant;

fn main() {
    for folder in std::env::args().skip(1) {
        let mut times: Vec<f64> = (0..9)
            .map(|_| {
                let start = Instant::now();
                let n = read(folder.as_ref()).map(|e| arrange(&e, Order::default(), false).len());
                std::hint::black_box(n).ok();
                start.elapsed().as_secs_f64() * 1000.
            })
            .collect();
        times.sort_by(f64::total_cmp);
        println!("{folder}: {:.2} ms", times[4]);
    }
}
