use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Limitador de peticiones con ventana deslizante (evita superar el cupo de Mouser).
#[derive(Debug)]
pub struct RateLimiter {
    max_calls: usize,
    window: Duration,
    timestamps: Mutex<VecDeque<Instant>>,
}

impl RateLimiter {
    pub fn new(max_calls: usize, window: Duration) -> Self {
        Self {
            max_calls,
            window,
            timestamps: Mutex::new(VecDeque::new()),
        }
    }

    pub fn disabled() -> Self {
        Self::new(0, Duration::from_secs(60))
    }

    /// Devuelve el tiempo de espera necesario antes de la siguiente petición.
    pub fn wait_duration(&self) -> Duration {
        if self.max_calls == 0 {
            return Duration::ZERO;
        }
        let now = Instant::now();
        let mut guard = self.timestamps.lock().unwrap_or_else(|e| e.into_inner());
        while let Some(front) = guard.front() {
            if now.duration_since(*front) >= self.window {
                guard.pop_front();
            } else {
                break;
            }
        }
        if guard.len() < self.max_calls {
            guard.push_back(now);
            Duration::ZERO
        } else {
            guard
                .front()
                .map(|oldest| self.window.saturating_sub(now.duration_since(*oldest)))
                .unwrap_or(Duration::from_secs(1))
        }
    }

    pub fn max_calls(&self) -> usize {
        self.max_calls
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limiter_allows_burst_then_waits() {
        let limiter = RateLimiter::new(2, Duration::from_secs(60));
        assert_eq!(limiter.wait_duration(), Duration::ZERO);
        assert_eq!(limiter.wait_duration(), Duration::ZERO);
        assert!(limiter.wait_duration() > Duration::ZERO);
    }

    #[test]
    fn disabled_limiter_never_waits() {
        let limiter = RateLimiter::disabled();
        for _ in 0..100 {
            assert_eq!(limiter.wait_duration(), Duration::ZERO);
        }
    }
}
