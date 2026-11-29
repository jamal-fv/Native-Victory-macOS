//! `VICTORY_FEED_AHEAD` (default on): depth ≥ 2 flushes one segment per execute under TITLE.

use std::sync::OnceLock;

/// `VICTORY_FEED_AHEAD` default on; `=0` off.
pub fn feed_ahead() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        std::env::var("VICTORY_FEED_AHEAD")
            .ok()
            .map(|v| v != "0")
            .unwrap_or(true)
    })
}

/// One segment per piece when feed-ahead is on and frame depth allows promotion.
pub fn flush_each_segment() -> bool {
    feed_ahead() && super::frame_depth::frame_depth() >= 2
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flush_requires_depth_two() {
        let _g = super::super::frame_depth::force_frame_depth(1);
        assert!(!flush_each_segment());
        drop(_g);
        let _g = super::super::frame_depth::force_frame_depth(2);
        assert_eq!(flush_each_segment(), feed_ahead());
    }
}
