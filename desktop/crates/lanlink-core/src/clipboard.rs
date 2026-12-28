use std::sync::{Arc, Mutex};

use crate::error::{CoreError, CoreResult};

pub trait ClipboardProvider: Send + Sync {
    fn read_text(&self) -> CoreResult<Option<String>>;
    fn write_text(&self, text: &str) -> CoreResult<()>;
}

/// Thread-safe in-memory clipboard used in headless servers and automated tests.
#[derive(Debug, Default, Clone)]
pub struct MemoryClipboard {
    value: Arc<Mutex<Option<String>>>,
}

impl MemoryClipboard {
    pub fn new() -> Self {
        Self::default()
    }
}

impl ClipboardProvider for MemoryClipboard {
    fn read_text(&self) -> CoreResult<Option<String>> {
        let guard = self
            .value
            .lock()
            .map_err(|_| CoreError::Internal("clipboard mutex poisoned".into()))?;
        Ok(guard.clone())
    }

    fn write_text(&self, text: &str) -> CoreResult<()> {
        let mut guard = self
            .value
            .lock()
            .map_err(|_| CoreError::Internal("clipboard mutex poisoned".into()))?;
        *guard = Some(text.to_string());
        Ok(())
    }
}

#[cfg(feature = "desktop-clipboard")]
pub struct ArboardClipboard {
    inner: Mutex<Option<arboard::Clipboard>>,
}

#[cfg(feature = "desktop-clipboard")]
impl ArboardClipboard {
    pub fn new() -> CoreResult<Self> {
        let cb = arboard::Clipboard::new().map_err(|e| CoreError::Internal(e.to_string()))?;
        Ok(Self {
            inner: Mutex::new(Some(cb)),
        })
    }

    pub fn try_or_memory() -> Arc<dyn ClipboardProvider> {
        match Self::new() {
            Ok(cb) => Arc::new(cb),
            Err(err) => {
                tracing::warn!("system clipboard unavailable ({err}); using in-memory fallback");
                Arc::new(MemoryClipboard::new())
            }
        }
    }
}

#[cfg(feature = "desktop-clipboard")]
impl ClipboardProvider for ArboardClipboard {
    fn read_text(&self) -> CoreResult<Option<String>> {
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| CoreError::Internal("clipboard mutex poisoned".into()))?;
        let Some(cb) = guard.as_mut() else {
            return Ok(None);
        };
        match cb.get_text() {
            Ok(text) => Ok(Some(text)),
            Err(arboard::Error::ContentNotAvailable) => Ok(None),
            Err(err) => Err(CoreError::Internal(format!("clipboard read failed: {err}"))),
        }
    }

    fn write_text(&self, text: &str) -> CoreResult<()> {
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| CoreError::Internal("clipboard mutex poisoned".into()))?;
        let cb = guard
            .as_mut()
            .ok_or_else(|| CoreError::Internal("clipboard not initialized".into()))?;
        cb.set_text(text.to_string())
            .map_err(|err| CoreError::Internal(format!("clipboard write failed: {err}")))
    }
}
