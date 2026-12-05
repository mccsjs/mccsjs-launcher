use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use mcl_core::{AppError, AppResult};

#[derive(Default)]
pub struct JobRegistry {
    inner: Mutex<HashMap<String, Arc<AtomicBool>>>,
}

impl JobRegistry {
    pub fn register(&self, id: &str) -> Arc<AtomicBool> {
        let token = Arc::new(AtomicBool::new(false));
        self.inner
            .lock()
            .expect("锁失败")
            .insert(id.to_owned(), token.clone());
        token
    }

    pub fn cancel(&self, id: &str) -> AppResult<()> {
        let jobs = self.inner.lock().expect("锁失败");
        match jobs.get(id) {
            Some(token) => {
                token.store(true, Ordering::Relaxed);
                Ok(())
            }
            None => Err(AppError::new("task_not_found", "任务不存在")),
        }
    }

    pub fn finish(&self, id: &str) {
        self.inner.lock().expect("锁失败").remove(id);
    }
}
