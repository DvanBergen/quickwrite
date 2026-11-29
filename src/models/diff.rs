/// Bounded maximum total tokens processed by the LCS matrix before falling back cleanly.
const MAX_DIFF_TOKENS: usize = 1_500;

/// Classification of one rendered token span in the preview diff view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffKind {
    Unchanged,
    Removed,
    Added,
}

/// Cohesive span of text grouped by diff kind for efficient UI layout rendering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffSegment {
    pub kind: DiffKind,
    pub text: String,
}

/// Computes merged word-and-whitespace diff segments between `original_text` and `rewritten_text`.
pub fn compute_word_diff(original_text: &str, rewritten_text: &str) -> Vec<DiffSegment> {
    if original_text == rewritten_text {
        return vec![DiffSegment {
            kind: DiffKind::Unchanged,
            text: rewritten_text.to_string(),
        }];
    }
    if original_text.is_empty() {
        return vec![DiffSegment {
            kind: DiffKind::Added,
            text: rewritten_text.to_string(),
        }];
    }
    if rewritten_text.is_empty() {
        return vec![DiffSegment {
            kind: DiffKind::Removed,
            text: original_text.to_string(),
        }];
    }

    let original_tokens = tokenize_preserving_whitespace(original_text);
    let rewritten_tokens = tokenize_preserving_whitespace(rewritten_text);
    if original_tokens.len().saturating_add(rewritten_tokens.len()) > MAX_DIFF_TOKENS {
        return vec![
            DiffSegment {
                kind: DiffKind::Removed,
                text: original_text.to_string(),
            },
            DiffSegment {
                kind: DiffKind::Added,
                text: rewritten_text.to_string(),
            },
        ];
    }

    let raw_segments = build_lcs_segments(&original_tokens, &rewritten_tokens);
    merge_adjacent_segments(raw_segments)
}

fn tokenize_preserving_whitespace(text: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    let mut chunk_start = 0;
    let mut prev_is_whitespace: Option<bool> = None;

    for (byte_index, character) in text.char_indices() {
        let is_whitespace = character.is_whitespace();
        if let Some(prev_flag) = prev_is_whitespace
            && prev_flag != is_whitespace
        {
            tokens.push(&text[chunk_start..byte_index]);
            chunk_start = byte_index;
        }
        prev_is_whitespace = Some(is_whitespace);
    }

    if chunk_start < text.len() {
        tokens.push(&text[chunk_start..]);
    }
    tokens
}

fn build_lcs_segments<'token>(
    original_tokens: &[&'token str],
    rewritten_tokens: &[&'token str],
) -> Vec<DiffSegment> {
    let rows = original_tokens.len() + 1;
    let cols = rewritten_tokens.len() + 1;
    let mut matrix = vec![0usize; rows.saturating_mul(cols)];

    for row_index in (0..original_tokens.len()).rev() {
        for col_index in (0..rewritten_tokens.len()).rev() {
            let cell_index = row_index * cols + col_index;
            if original_tokens[row_index] == rewritten_tokens[col_index] {
                matrix[cell_index] = matrix[(row_index + 1) * cols + (col_index + 1)] + 1;
            } else {
                let skip_original = matrix[(row_index + 1) * cols + col_index];
                let skip_rewritten = matrix[row_index * cols + (col_index + 1)];
                matrix[cell_index] = skip_original.max(skip_rewritten);
            }
        }
    }

    let mut segments = Vec::new();
    let mut row_cursor = 0;
    let mut col_cursor = 0;
    while row_cursor < original_tokens.len() && col_cursor < rewritten_tokens.len() {
        if original_tokens[row_cursor] == rewritten_tokens[col_cursor] {
            segments.push(DiffSegment {
                kind: DiffKind::Unchanged,
                text: original_tokens[row_cursor].to_string(),
            });
            row_cursor += 1;
            col_cursor += 1;
            continue;
        }
        let skip_original = matrix[(row_cursor + 1) * cols + col_cursor];
        let skip_rewritten = matrix[row_cursor * cols + (col_cursor + 1)];
        if skip_original >= skip_rewritten {
            segments.push(DiffSegment {
                kind: DiffKind::Removed,
                text: original_tokens[row_cursor].to_string(),
            });
            row_cursor += 1;
        } else {
            segments.push(DiffSegment {
                kind: DiffKind::Added,
                text: rewritten_tokens[col_cursor].to_string(),
            });
            col_cursor += 1;
        }
    }

    while row_cursor < original_tokens.len() {
        segments.push(DiffSegment {
            kind: DiffKind::Removed,
            text: original_tokens[row_cursor].to_string(),
        });
        row_cursor += 1;
    }
    while col_cursor < rewritten_tokens.len() {
        segments.push(DiffSegment {
            kind: DiffKind::Added,
            text: rewritten_tokens[col_cursor].to_string(),
        });
        col_cursor += 1;
    }

    segments
}

fn merge_adjacent_segments(raw_segments: Vec<DiffSegment>) -> Vec<DiffSegment> {
    let mut merged: Vec<DiffSegment> = Vec::with_capacity(raw_segments.len());
    for segment in raw_segments {
        if let Some(last_segment) = merged.last_mut()
            && last_segment.kind == segment.kind
        {
            last_segment.text.push_str(&segment.text);
            continue;
        }
        merged.push(segment);
    }
    merged
}
