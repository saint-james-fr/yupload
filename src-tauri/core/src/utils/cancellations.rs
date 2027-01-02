use std::collections::HashMap;
use tokio_util::sync::CancellationToken;

/// Operation types that can be cancelled
pub const OP_TYPE_BULK_VIDEO_CREATION: &str = "bulk_video_creation";
pub const OP_TYPE_AUDIO_NORMALIZATION: &str = "audio_normalization";
pub const OP_TYPE_YOUTUBE_UPLOAD: &str = "youtube_upload";

/// The operations under way. One of each type at a time.
#[derive(Default)]
pub struct Cancellations(HashMap<String, (CancellationToken, Vec<CancellationToken>)>);

impl Cancellations {
    /// Registers an operation: its token, and one per item that it cancels too.
    pub fn begin(
        &mut self,
        operation_type: &str,
        items: usize,
    ) -> Result<(CancellationToken, Vec<CancellationToken>), String> {
        if self.is_running(operation_type) {
            return Err("The previous run is still going: wait for it to end".to_string());
        }
        let token = CancellationToken::new();
        let tokens = (token.clone(), (0..items).map(|_| token.child_token()).collect());
        self.0.insert(operation_type.to_string(), tokens.clone());
        Ok(tokens)
    }

    pub fn end(&mut self, operation_type: &str) {
        self.0.remove(operation_type);
    }

    pub fn is_running(&self, operation_type: &str) -> bool {
        self.0.contains_key(operation_type)
    }

    pub fn cancel(&self, operation_type: &str) -> bool {
        let found = self.0.get(operation_type);
        found.inspect(|(token, _)| token.cancel()).is_some()
    }

    pub fn cancel_item(&self, operation_type: &str, item_id: &str) -> bool {
        let found = self.0.get(operation_type).zip(item_id.parse::<usize>().ok());
        let item = found.and_then(|((_, items), index)| items.get(index));
        item.inspect(|token| token.cancel()).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancelling_reaches_every_item_and_a_second_run_waits_for_the_first() {
        let mut state = Cancellations::default();
        let (all, items) = state.begin("upload", 2).unwrap();

        assert!(state.cancel_item("upload", "1"));
        assert!(!state.cancel_item("upload", "2"));
        assert!(items[1].is_cancelled() && !items[0].is_cancelled() && !all.is_cancelled());

        assert!(state.cancel("upload"));
        assert!(items[0].is_cancelled());
        // Cancelled, but not over yet: a new run would share its files and its progress events.
        assert!(state.begin("upload", 1).is_err());
        state.end("upload");
        assert!(!state.cancel("upload"));
        assert!(state.begin("upload", 1).is_ok());
    }
}
