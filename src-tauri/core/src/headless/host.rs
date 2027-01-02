//! A host that is only folders and a file: no window, no browser.

use crate::infrastructure::store::FileStore;
use crate::Host;
use anyhow::Result;
use serde_json::Value;
use std::path::PathBuf;

pub struct FileHost {
    data_dir: PathBuf,
    resource_dir: Option<PathBuf>,
    store: FileStore,
}

impl FileHost {
    /// `resource_dir` holds `binaries/` and `resources/`, when they ship with the program.
    pub fn new(data_dir: PathBuf, resource_dir: Option<PathBuf>) -> Self {
        Self { store: FileStore::new(&data_dir), data_dir, resource_dir }
    }
}

impl Host for FileHost {
    fn resource_dir(&self) -> Option<PathBuf> {
        self.resource_dir.clone()
    }

    fn data_dir(&self) -> Result<PathBuf> {
        Ok(self.data_dir.clone())
    }

    fn get(&self, key: &str) -> Result<Option<Value>> {
        self.store.get(key)
    }

    fn set(&self, key: &str, value: Value) -> Result<()> {
        self.store.set(key, value)
    }

    fn delete(&self, key: &str) -> Result<()> {
        self.store.delete(key)
    }

    /// Nobody watches: agents ask for the state of their batches.
    fn emit(&self, _event: &str, _payload: Value) {}

    /// There may be no browser here: the user opens the page where they are.
    fn open_url(&self, url: &str) -> Result<()> {
        eprintln!("\nOpen this page in your browser:\n\n{url}\n");
        Ok(())
    }
}
