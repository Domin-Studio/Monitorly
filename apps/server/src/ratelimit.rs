//! In-memory token buckets. One process serves an installation, so no shared store is needed.

use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

use monitorly_core::{Error, Result};

#[derive(Default)]
pub struct RateLimiter {
    buckets: Mutex<HashMap<String, (f64, Instant)>>,
}

impl RateLimiter {
    /// Allows `burst` requests at once and refills over `per`.
    pub fn check(&self, key: &str, burst: u32, per: Duration) -> Result<()> {
        self.take(key, burst, per, 1.0)
    }

    /// Fails when `check` would, without using anything up.
    pub fn peek(&self, key: &str, burst: u32, per: Duration) -> Result<()> {
        self.take(key, burst, per, 0.0)
    }

    fn take(&self, key: &str, burst: u32, per: Duration, cost: f64) -> Result<()> {
        let now = Instant::now();
        let rate = f64::from(burst) / per.as_secs_f64();
        let mut map = self.buckets.lock().unwrap_or_else(|e| e.into_inner());
        if map.len() > 50_000 {
            // Full buckets carry no information. The cap also bounds memory under an address flood.
            map.retain(|_, (_, at)| now.duration_since(*at) < Duration::from_secs(300));
            if map.len() > 200_000 {
                map.clear();
            }
        }
        let (tokens, at) = map.entry(key.to_owned()).or_insert((burst.into(), now));
        *tokens = (*tokens + now.duration_since(*at).as_secs_f64() * rate).min(burst.into());
        *at = now;
        if *tokens < 1.0 {
            return Err(Error::RateLimited {
                retry_after_secs: ((1.0 - *tokens) / rate).ceil().max(1.0) as u64,
            });
        }
        *tokens -= cost;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn burst_then_refill() {
        let l = RateLimiter::default();
        let check = |k| l.check(k, 2, Duration::from_millis(100));
        assert!(check("a").is_ok() && check("a").is_ok());
        assert!(matches!(check("a"), Err(Error::RateLimited { retry_after_secs: 1 })));
        assert!(l.peek("a", 2, Duration::from_millis(100)).is_err());
        assert!((0..9).all(|_| l.peek("c", 2, Duration::from_millis(100)).is_ok()));
        assert!(check("b").is_ok(), "keys are independent");
        std::thread::sleep(Duration::from_millis(60));
        assert!(check("a").is_ok());
    }
}
