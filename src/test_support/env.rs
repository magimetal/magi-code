use std::{
    ffi::{OsStr, OsString},
    sync::{Mutex, MutexGuard, OnceLock},
};

static ENV_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

pub(crate) struct EnvGuard {
    _guard: MutexGuard<'static, ()>,
}

impl EnvGuard {
    pub(crate) fn set_var<K: AsRef<OsStr>, V: AsRef<OsStr>>(&self, key: K, value: V) {
        // SAFETY: EnvGuard holds the global test environment mutex while mutating process env.
        unsafe { std::env::set_var(key, value) };
    }

    pub(crate) fn remove_var<K: AsRef<OsStr>>(&self, key: K) {
        // SAFETY: EnvGuard holds the global test environment mutex while mutating process env.
        unsafe { std::env::remove_var(key) };
    }

    pub(crate) fn save(&self, name: &'static str) -> SavedEnvVar<'_> {
        SavedEnvVar {
            name,
            value: std::env::var_os(name),
            guard: self,
        }
    }
}

pub(crate) fn env_lock() -> EnvGuard {
    EnvGuard {
        _guard: ENV_LOCK.get_or_init(|| Mutex::new(())).lock().unwrap(),
    }
}

pub(crate) struct SavedEnvVar<'a> {
    name: &'static str,
    value: Option<OsString>,
    guard: &'a EnvGuard,
}

impl Drop for SavedEnvVar<'_> {
    fn drop(&mut self) {
        match self.value.as_ref() {
            Some(value) => self.guard.set_var(self.name, value),
            None => self.guard.remove_var(self.name),
        }
    }
}
