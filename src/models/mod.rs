pub mod diff;
pub mod rewrite;

pub use diff::{DiffKind, DiffSegment, compute_word_diff};
pub use rewrite::{
    MAX_CUSTOM_INSTRUCTION_BYTES, MAX_INPUT_TEXT_BYTES, ProviderOrigin, RewriteAction,
    RewriteOutput, RewriteRequest, RewriteValidationError, build_system_prompt, build_user_prompt,
    normalize_source_text, sanitize_model_output, validate_rewrite_action,
};
