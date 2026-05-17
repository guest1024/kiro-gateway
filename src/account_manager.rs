#![allow(dead_code, unused_imports)]
use crate::auth::AuthManager;
use crate::error::{Error, Result};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

const RECOVERY_TIMEOUT_SECS: u64 = 60;
const MAX_BACKOFF_MULTIPLIER: u32 = 1440;
const PROBABILISTIC_RETRY_CHANCE: f64 = 0.10;

#[derive(Debug, Clone, Default)]
pub struct AccountStats {
    pub total_requests: u64,
    pub successful_requests: u64,
    pub failed_requests: u64,
}

pub struct Account {
    pub id: String,
    pub auth_manager: Arc<AuthManager>,
    pub failures: u32,
    pub last_failure_time: Option<Instant>,
    pub stats: AccountStats,
}

impl Account {
    pub fn new(id: String, auth_manager: Arc<AuthManager>) -> Self {
        Self {
            id,
            auth_manager,
            failures: 0,
            last_failure_time: None,
            stats: AccountStats::default(),
        }
    }

    pub fn is_in_cooldown(&self) -> bool {
        if self.failures == 0 {
            return false;
        }
        let Some(last_failure) = self.last_failure_time else {
            return false;
        };
        let backoff = (2u64.saturating_pow(self.failures.saturating_sub(1)))
            .min(MAX_BACKOFF_MULTIPLIER as u64);
        let effective_timeout = Duration::from_secs(RECOVERY_TIMEOUT_SECS * backoff);
        last_failure.elapsed() < effective_timeout
    }

    pub fn should_probabilistic_retry(&self) -> bool {
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash, Hasher};
        let mut hasher = DefaultHasher::new();
        std::time::SystemTime::now().hash(&mut hasher);
        let val = (hasher.finish() as f64) / (u64::MAX as f64);
        val < PROBABILISTIC_RETRY_CHANCE
    }
}

pub struct AccountManager {
    accounts: Mutex<Vec<Account>>,
    current_index: Mutex<usize>,
}

impl AccountManager {
    pub fn new(accounts: Vec<Account>) -> Self {
        Self {
            accounts: Mutex::new(accounts),
            current_index: Mutex::new(0),
        }
    }

    pub async fn get_next_account(&self, exclude: &[String]) -> Option<Arc<AuthManager>> {
        let accounts = self.accounts.lock().await;
        let start = *self.current_index.lock().await;
        let n = accounts.len();

        if n == 0 {
            return None;
        }

        if n == 1 {
            let acc = &accounts[0];
            if exclude.contains(&acc.id) {
                return None;
            }
            return Some(acc.auth_manager.clone());
        }

        for i in 0..n {
            let idx = (start + i) % n;
            let acc = &accounts[idx];

            if exclude.contains(&acc.id) {
                continue;
            }

            if acc.is_in_cooldown() && !acc.should_probabilistic_retry() {
                continue;
            }

            return Some(acc.auth_manager.clone());
        }

        None
    }

    pub async fn report_success(&self, account_id: &str) {
        let mut accounts = self.accounts.lock().await;
        if let Some(pos) = accounts.iter().position(|a| a.id == account_id) {
            accounts[pos].failures = 0;
            accounts[pos].last_failure_time = None;
            accounts[pos].stats.total_requests += 1;
            accounts[pos].stats.successful_requests += 1;
            *self.current_index.lock().await = pos;
        }
    }

    pub async fn report_failure(&self, account_id: &str) {
        let mut accounts = self.accounts.lock().await;
        if let Some(acc) = accounts.iter_mut().find(|a| a.id == account_id) {
            acc.failures += 1;
            acc.last_failure_time = Some(Instant::now());
            acc.stats.total_requests += 1;
            acc.stats.failed_requests += 1;
            tracing::warn!(
                account = %account_id,
                failures = acc.failures,
                "Account failure recorded"
            );
        }
    }

    pub async fn account_count(&self) -> usize {
        self.accounts.lock().await.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_auth() -> Arc<AuthManager> {
        Arc::new(
            AuthManager::new(
                "test-token".to_string(),
                "us-east-1".to_string(),
                None,
                None,
                None,
            )
            .unwrap(),
        )
    }

    #[tokio::test]
    async fn test_single_account_always_returned() {
        let acc = Account::new("acc1".to_string(), make_auth());
        let mgr = AccountManager::new(vec![acc]);
        let result = mgr.get_next_account(&[]).await;
        assert!(result.is_some());
    }

    #[tokio::test]
    async fn test_excluded_account_skipped() {
        let acc = Account::new("acc1".to_string(), make_auth());
        let mgr = AccountManager::new(vec![acc]);
        let result = mgr.get_next_account(&["acc1".to_string()]).await;
        assert!(result.is_none());
    }

    #[tokio::test]
    async fn test_report_success_resets_failures() {
        let mut acc = Account::new("acc1".to_string(), make_auth());
        acc.failures = 3;
        acc.last_failure_time = Some(Instant::now());
        let mgr = AccountManager::new(vec![acc]);
        mgr.report_success("acc1").await;
        let accounts = mgr.accounts.lock().await;
        assert_eq!(accounts[0].failures, 0);
        assert!(accounts[0].last_failure_time.is_none());
    }

    #[tokio::test]
    async fn test_report_failure_increments() {
        let acc = Account::new("acc1".to_string(), make_auth());
        let mgr = AccountManager::new(vec![acc]);
        mgr.report_failure("acc1").await;
        mgr.report_failure("acc1").await;
        let accounts = mgr.accounts.lock().await;
        assert_eq!(accounts[0].failures, 2);
    }

    #[test]
    fn test_is_in_cooldown_no_failures() {
        let acc = Account::new("acc1".to_string(), make_auth());
        assert!(!acc.is_in_cooldown());
    }

    #[test]
    fn test_is_in_cooldown_recent_failure() {
        let mut acc = Account::new("acc1".to_string(), make_auth());
        acc.failures = 1;
        acc.last_failure_time = Some(Instant::now());
        assert!(acc.is_in_cooldown());
    }

    #[test]
    fn test_is_in_cooldown_old_failure() {
        let mut acc = Account::new("acc1".to_string(), make_auth());
        acc.failures = 1;
        acc.last_failure_time = Some(Instant::now() - Duration::from_secs(120));
        assert!(!acc.is_in_cooldown());
    }

    #[tokio::test]
    async fn test_sticky_behavior() {
        let acc1 = Account::new("acc1".to_string(), make_auth());
        let acc2 = Account::new("acc2".to_string(), make_auth());
        let mgr = AccountManager::new(vec![acc1, acc2]);
        mgr.report_success("acc2").await;
        let result = mgr.get_next_account(&[]).await;
        assert!(result.is_some());
        let idx = *mgr.current_index.lock().await;
        assert_eq!(idx, 1);
    }
}
