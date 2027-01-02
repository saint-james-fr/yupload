use crate::infrastructure::logging::{log_files, logs_dir};
use crate::host::TauriHost;
use tauri::AppHandle;
use tauri_plugin_dialog::DialogExt;

/// Asks where to save, then writes every log to one text file. Returns its path.
#[tauri::command]
pub async fn export_logs(app: AppHandle) -> Result<String, String> {
    let files = log_files(&logs_dir(&TauriHost(app.clone())).map_err(|e| e.to_string())?);
    let now = chrono::Local::now();
    let target = app
        .dialog()
        .file()
        .set_title("Save logs as...")
        .set_file_name(format!("yupload-logs-{}.txt", now.format("%Y%m%d-%H%M%S")))
        .add_filter("Text files", &["txt"])
        .add_filter("All files", &["*"])
        .blocking_save_file()
        .ok_or("Export cancelled by user")?
        .into_path()
        .map_err(|e| format!("Cannot save the logs there: {e}"))?;

    let mut text = format!("Yupload logs, exported {}\n", now.format("%Y-%m-%d %H:%M:%S"));
    for file in files {
        text.push_str(&format!("\n--- {} ---\n", file.file_name().unwrap_or_default().to_string_lossy()));
        match std::fs::read(&file) {
            Ok(content) => text.push_str(&String::from_utf8_lossy(&content)),
            Err(e) => text.push_str(&format!("Error reading file: {e}\n")),
        }
    }
    std::fs::write(&target, text).map_err(|e| format!("Failed to write export file: {e}"))?;
    Ok(target.to_string_lossy().into_owned())
}
