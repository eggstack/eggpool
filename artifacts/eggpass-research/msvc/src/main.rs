use std::sync::atomic::{AtomicU64, Ordering};
fn main() { let c = AtomicU64::new(0); let _ = c.try_update(Ordering::Relaxed, Ordering::Relaxed, |v| Some(v + 1)); println!("ok"); }
