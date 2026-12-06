use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub struct LoginRateLimiter {
    window: Duration,
    max_attempts: usize,
    attempts: Mutex<HashMap<String, VecDeque<Instant>>>,
}

impl LoginRateLimiter {
    pub fn new(window: Duration, max_attempts: usize) -> Self {
        Self {
            window,
            max_attempts,
            attempts: Mutex::new(HashMap::new()),
        }
    }

    pub fn check_and_record(&self, key: &str) -> Result<(), u64> {
        let now = Instant::now();
        let mut guard = self.attempts.lock().expect("rate limiter mutex poisoned");
        if guard.len() > 2048 {
            guard.retain(|_, q| {
                q.back().is_some_and(|ts| now.duration_since(*ts) < self.window)
            });
        }

        let queue = guard.entry(key.to_string()).or_default();
        while let Some(&front) = queue.front() {
            if now.duration_since(front) >= self.window {
                queue.pop_front();
            } else {
                break;
            }
        }

        if queue.len() >= self.max_attempts {
            let oldest = queue.front().copied().unwrap_or(now);
            let wait = self
                .window
                .saturating_sub(now.duration_since(oldest))
                .as_secs()
                .max(1);
            return Err(wait);
        }

        queue.push_back(now);
        Ok(())
    }

    pub fn clear_key(&self, key: &str) {
        if let Ok(mut guard) = self.attempts.lock() {
            guard.remove(key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_after_max_attempts_and_clears_on_reset() {
        let limiter = LoginRateLimiter::new(Duration::from_secs(300), 3);
        assert!(limiter.check_and_record("127.0.0.1:admin").is_ok());
        assert!(limiter.check_and_record("127.0.0.1:admin").is_ok());
        assert!(limiter.check_and_record("127.0.0.1:admin").is_ok());
        assert!(limiter.check_and_record("127.0.0.1:admin").is_err());

        limiter.clear_key("127.0.0.1:admin");
        assert!(limiter.check_and_record("127.0.0.1:admin").is_ok());
    }
}
