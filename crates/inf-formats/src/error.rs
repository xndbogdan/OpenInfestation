//! Errors shared by the file-format readers.

use thiserror::Error;

/// Result type used across the format readers.
pub type Result<T> = std::result::Result<T, Error>;

/// Everything that can go wrong while reading a game file.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum Error {
    #[error(
        "unexpected end of input at byte {offset:#x} while reading {context}: needed {needed} bytes, input length is {input_len}"
    )]
    /// The data ends too early.
    UnexpectedEof {
        offset: usize,
        needed: usize,
        input_len: usize,
        context: &'static str,
    },

    /// A size calculation overflowed.
    #[error("integer overflow at byte {offset:#x} while computing {context}")]
    IntegerOverflow {
        offset: usize,
        context: &'static str,
    },

    /// Unused bytes remain after the preload data.
    #[error("PreLoad.dat has {remaining} trailing bytes after byte {offset:#x}")]
    TrailingPreloadBytes { offset: usize, remaining: usize },

    /// A scene tree node has an unknown kind.
    #[error("invalid scene-tree node kind {kind} at byte {offset:#x}")]
    InvalidNodeKind { offset: usize, kind: u8 },

    /// A scene tree is nested deeper than allowed.
    #[error("scene-tree nesting exceeds the supported depth of {max_depth}")]
    SceneTreeTooDeep { max_depth: usize },

    /// An overlay file name is not valid.
    #[error("invalid overlay filename {name:?}")]
    InvalidOverlayFilename { name: String },

    /// A handler has a negative item count.
    #[error("handler {handler} has unsupported negative request count {count}")]
    NegativeHandlerCount { handler: u8, count: i16 },

    #[error(
        "handler 3 atlas rectangle at byte {offset:#x} is inverted: ({x_start},{y_start})..({x_end},{y_end})"
    )]
    /// A texture atlas rectangle is upside down.
    InvertedAtlasRectangle {
        offset: usize,
        x_start: u16,
        y_start: u16,
        x_end: u16,
        y_end: u16,
    },

    #[error(
        "handler 8 sub-block at byte {offset:#x} contains no entries before requested count {requested} was reached"
    )]
    /// A model sub-block is empty although items were requested.
    EmptyModelSubBlock { offset: usize, requested: u32 },

    #[error(
        "handler 8 accumulated {actual} entries, but PreLoad.dat requested exactly {requested}"
    )]
    /// The model count in a sub-block does not match the request.
    ModelEntryCountMismatch { requested: u32, actual: u32 },

    /// Unused bytes remain after the overlay data.
    #[error("OVL has {remaining} trailing bytes after byte {offset:#x}")]
    TrailingOverlayBytes { offset: usize, remaining: usize },
}
