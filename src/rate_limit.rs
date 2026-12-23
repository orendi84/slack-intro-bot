//! Sliding-window rate limiting with burst protection.

use std::{collections::VecDeque, time::Duration};

use tokio::{sync::Mutex, time::Instant};

const WINDOW: Duration = Duration::from_secs(60);
const BURST_WINDOW: Duration = Duration::from_secs(1);

#[derive(Debug)]
pub struct RateLimiter {
    per_minute: usize,
    burst: usize,
    calls: Mutex<VecDeque<Instant>>,
}

impl RateLimiter {
    pub fn new(per_minute: usize, burst: usize) -> Self {
        Self {
            per_minute: per_minute.max(1),
            burst: burst.max(1),
            calls: Mutex::default(),
        }
    }

    /// Wait until another call is allowed, then record it.
    pub async fn acquire(&self) {
        let mut calls = self.calls.lock().await;
        loop {
            let now = Instant::now();
            while calls.front().is_some_and(|t| now - *t >= WINDOW) {
                calls.pop_front();
            }
            let wait = match calls.front() {
                Some(oldest) if calls.len() >= self.per_minute => WINDOW - (now - *oldest),
                _ if calls.iter().filter(|t| now - **t < BURST_WINDOW).count() >= self.burst => {
                    BURST_WINDOW
                }
                _ => break,
            };
            tracing::debug!(seconds = wait.as_secs_f32(), "rate limit reached, waiting");
            tokio::time::sleep(wait).await;
        }
        calls.push_back(Instant::now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn enforces_burst_and_window() {
        let limiter = RateLimiter::new(5, 2);
        let start = Instant::now();
        for _ in 0..2 {
            limiter.acquire().await;
        }
        assert_eq!(start.elapsed(), Duration::ZERO);
        limiter.acquire().await;
        assert_eq!(start.elapsed(), BURST_WINDOW);
        for _ in 0..3 {
            limiter.acquire().await;
        }
        assert_eq!(start.elapsed(), WINDOW);
    }
}
