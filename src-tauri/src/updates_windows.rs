//! Windows engineering builds have no public release channel. Do not even
//! query GitHub or offer the macOS-only historical transition on Windows.
use crate::{
    Services,
    protocol::{NativeResult, ProductRequest},
};
use serde_json::{Value, json};

#[path = "update_manifest.rs"]
mod manifest;
pub(crate) use manifest::version;

#[derive(Default)]
pub(crate) struct Updates;

impl Updates {
    pub(crate) async fn call(
        &self,
        _: &tauri::AppHandle,
        _: &Services,
        _: &ProductRequest,
    ) -> NativeResult<Value> {
        Ok(json!({"status":"disabled","currentVersion":env!("CARGO_PKG_VERSION"),"version":null}))
    }
}

#[tauri::command]
pub(crate) async fn vesivo_transition() -> Result<(), ()> {
    Err(())
}
