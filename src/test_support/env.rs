use std::sync::{Mutex, MutexGuard, OnceLock};

static ENV_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

pub(crate) fn env_lock() -> MutexGuard<'static, ()> {
    ENV_LOCK.get_or_init(|| Mutex::new(())).lock().unwrap()
}

pub(crate) fn set_env_var<K: AsRef<std::ffi::OsStr>, V: AsRef<std::ffi::OsStr>>(key: K, value: V) {
    // SAFETY: tests that mutate process environment hold global test_support::env_lock.
    unsafe { std::env::set_var(key, value) };
}

pub(crate) fn remove_env_var<K: AsRef<std::ffi::OsStr>>(key: K) {
    // SAFETY: tests that mutate process environment hold global test_support::env_lock.
    unsafe { std::env::remove_var(key) };
}

pub(crate) struct SavedEnvVar {
    name: &'static str,
    value: Option<std::ffi::OsString>,
}

impl SavedEnvVar {
    pub(crate) fn capture(name: &'static str) -> Self {
        Self {
            name,
            value: std::env::var_os(name),
        }
    }
}

impl Drop for SavedEnvVar {
    fn drop(&mut self) {
        match self.value.as_ref() {
            Some(value) => set_env_var(self.name, value),
            None => remove_env_var(self.name),
        }
    }
}
