use alloc::string::String;
use alloc::vec::Vec;

use crate::span::ByteRange;

/// 7-category non-literal placeholder classification for Markdown and `.gm`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaceholderKind {
    InlineCode,
    NumberPlaceholder,
    ExprOrMath,
    BareUrlOrLinkTarget,
    RefOrCitation,
    RedactedPlaceholder,
    TransparentAnchor,
}

impl PlaceholderKind {
    pub const fn pseudo_symbol(self) -> &'static str {
        match self {
            Self::InlineCode => "<CODE>",
            Self::NumberPlaceholder => "<NUM>",
            Self::ExprOrMath => "<MATH>",
            Self::BareUrlOrLinkTarget => "<URL>",
            Self::RefOrCitation => "<CITE>",
            Self::RedactedPlaceholder => "<HIDE>",
            Self::TransparentAnchor => "",
        }
    }

    pub const fn is_transparent(self) -> bool {
        matches!(self, Self::TransparentAnchor)
    }
}

/// English article/number hints attached to placeholders (`LTeX+` DummyGenerator style).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnNumberHint {
    SingularConsonant,
    SingularVowel,
    Plural,
}

/// Korean final consonant (batchim) hint for postposition validation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatchimHint {
    Yes,
    No,
    Unknown,
}

/// Monotonic placeholder record emitted by the markup frontend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaceholderEntry {
    pub id: u32,
    pub kind: PlaceholderKind,
    /// Range in original source document.
    pub source_range: ByteRange,
    /// Range in projected prose string (equal-length synthetic marker, or empty if transparent).
    pub projected_range: ByteRange,
    pub numeric_context: bool,
    pub followed_by_case_particle: bool,
    pub en_hint: EnNumberHint,
    pub ko_batchim: BatchimHint,
}

/// Mapping unit between projected prose and source UTF-8 bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProjectionSegment {
    pub proj_start: u32,
    pub proj_end: u32,
    pub src_start: u32,
    pub src_end: u32,
    pub placeholder_id: Option<u32>,
}

/// Projected natural-language prose alongside inverse source byte map and placeholders.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TextProjection {
    pub projected: String,
    pub segments: Vec<ProjectionSegment>,
    pub placeholders: Vec<PlaceholderEntry>,
    pub transparent_source_ranges: Vec<ByteRange>,
}

impl TextProjection {
    /// Map a projected half-open byte range back into the original source document (`O(log S)`).
    pub fn to_source_range(&self, proj_range: ByteRange) -> ByteRange {
        if self.segments.is_empty() {
            return proj_range;
        }
        let non_empty = proj_range.start < proj_range.end;
        let map_point = |pt: u32, is_end: bool| -> Option<u32> {
            // Find the rightmost segment whose `proj_start <= pt`.
            let idx = self.segments.partition_point(|s| s.proj_start <= pt);
            let candidates = if idx > 0 {
                // Also inspect immediate neighbors at exact segment boundaries.
                let lo = idx.saturating_sub(2);
                let hi = (idx + 1).min(self.segments.len());
                &self.segments[lo..hi]
            } else {
                &self.segments[..self.segments.len().min(1)]
            };
            let matches_strict = |seg: &ProjectionSegment| -> bool {
                if !non_empty {
                    seg.proj_start <= pt && pt <= seg.proj_end
                } else if !is_end {
                    seg.proj_start <= pt && pt < seg.proj_end
                } else {
                    seg.proj_start < pt && pt <= seg.proj_end
                }
            };
            for seg in candidates.iter().filter(|s| matches_strict(s)).chain(
                candidates
                    .iter()
                    .filter(|s| s.proj_start <= pt && pt <= s.proj_end),
            ) {
                let off = pt - seg.proj_start;
                let mapped = if seg.placeholder_id.is_some() {
                    if (!is_end && pt == seg.proj_start) || (is_end && pt != seg.proj_end) {
                        seg.src_start
                    } else {
                        seg.src_end
                    }
                } else {
                    (seg.src_start + off).min(seg.src_end)
                };
                return Some(mapped);
            }
            None
        };

        let mut src_start = map_point(proj_range.start, false);
        let mut src_end = map_point(proj_range.end, true);

        // Fallback scan if out-of-order segments were constructed manually in tests.
        if src_start.is_none() || src_end.is_none() {
            for seg in &self.segments {
                if src_start.is_none()
                    && seg.proj_start <= proj_range.start
                    && proj_range.start <= seg.proj_end
                {
                    let off = proj_range.start - seg.proj_start;
                    src_start = Some(if seg.placeholder_id.is_some() {
                        if proj_range.start == seg.proj_start {
                            seg.src_start
                        } else {
                            seg.src_end
                        }
                    } else {
                        (seg.src_start + off).min(seg.src_end)
                    });
                }
                if src_end.is_none()
                    && seg.proj_start <= proj_range.end
                    && proj_range.end <= seg.proj_end
                {
                    let off = proj_range.end - seg.proj_start;
                    src_end = Some(if seg.placeholder_id.is_some() {
                        if proj_range.end == seg.proj_end {
                            seg.src_end
                        } else {
                            seg.src_start
                        }
                    } else {
                        (seg.src_start + off).min(seg.src_end)
                    });
                }
            }
        }

        match (src_start, src_end) {
            (Some(s), Some(e)) => ByteRange::new(s, e.max(s)),
            _ => proj_range,
        }
    }

    /// Check whether replacing `src_range` would illegally cross a transparent anchor `[index]` (`O(log R)`).
    pub fn overlaps_transparent(&self, src_range: ByteRange) -> bool {
        if self.transparent_source_ranges.is_empty() {
            return false;
        }
        let idx = self
            .transparent_source_ranges
            .partition_point(|t| t.end <= src_range.start);
        let hi = (idx + 2).min(self.transparent_source_ranges.len());
        self.transparent_source_ranges[idx..hi].iter().any(|t| {
            (src_range.start < t.start && t.end <= src_range.end) || src_range.overlaps(*t)
        })
    }

    pub fn placeholder_at_projected(&self, offset: u32) -> Option<&PlaceholderEntry> {
        if self.placeholders.is_empty() {
            return None;
        }
        let idx = self
            .placeholders
            .partition_point(|p| p.projected_range.end <= offset);
        if let Some(p) = self.placeholders.get(idx) {
            if p.projected_range.start <= offset && offset < p.projected_range.end {
                return Some(p);
            }
        }
        None
    }
}
