#[path = "../examples/benchmark/guest.rs"]
mod wave;
use sha2::{Digest, Sha256};

#[test]
fn native_reference() {
    let mut hash = Sha256::new();
    let mut out = wave::Commands::new();
    for t in 0..2000 {
        wave::frame(t, 0, &mut out);
        for word in &out.0[..out.bytes() / 4] {
            hash.update(word.to_le_bytes());
        }
    }
    assert_eq!(
        format!("{:x}", hash.finalize()),
        include_str!("wave.sha256").trim()
    );
}
