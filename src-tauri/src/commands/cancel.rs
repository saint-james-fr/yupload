use crate::state::CancellationState;

pub use crate::utils::cancellations::*;

/// Cancel an entire operation (all items)
#[tauri::command]
pub async fn cancel_operation(
    operation_type: String,
    cancellation_state: tauri::State<'_, CancellationState>,
) -> Result<(), String> {
    if !cancellation_state.lock().await.cancel(&operation_type) {
        return Err(format!("No active operation of type: {}", operation_type));
    }
    tracing::info!("Cancellation requested for operation: {}", operation_type);
    Ok(())
}

/// Cancel a specific item within an operation
#[tauri::command]
pub async fn cancel_item(
    operation_type: String,
    item_id: String,
    cancellation_state: tauri::State<'_, CancellationState>,
) -> Result<(), String> {
    if !cancellation_state.lock().await.cancel_item(&operation_type, &item_id) {
        return Err(format!("No active item {} in operation: {}", item_id, operation_type));
    }
    tracing::info!("Cancellation requested for item {} in operation: {}", item_id, operation_type);
    Ok(())
}
