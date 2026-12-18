use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

use crate::install::{Language, LoadError, LocalModel, ModelId};

/// Local whisper.cpp runtime. The model stays in memory after a verified load.
pub struct WhisperRuntime {
    context: Option<WhisperContext>,
}

impl WhisperRuntime {
    pub fn new() -> Self {
        Self { context: None }
    }
}

impl Default for WhisperRuntime {
    fn default() -> Self {
        Self::new()
    }
}

impl LocalModel for WhisperRuntime {
    fn load(&mut self, _model: ModelId, bytes: &[u8]) -> Result<(), LoadError> {
        let context =
            WhisperContext::new_from_buffer_with_params(bytes, WhisperContextParameters::default())
                .map_err(|_| LoadError)?;
        self.context = Some(context);
        Ok(())
    }

    fn transcribe(&mut self, samples: &[f32], language: Language) -> Option<String> {
        let context = self.context.as_ref()?;
        let mut state = context.create_state().ok()?;
        let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        params.set_language(Some(language.as_str()));
        params.set_translate(false);
        params.set_print_progress(false);
        params.set_print_realtime(false);
        params.set_print_timestamps(false);
        params.set_no_context(true);
        state.full(params, samples).ok()?;
        let mut text = String::new();
        for segment in state.as_iter() {
            if let Ok(piece) = segment.to_str() {
                text.push_str(piece);
            }
        }
        let trimmed = text.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    }
}
