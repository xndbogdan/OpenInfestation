//! The error type shared by the installation, scene and resource loading code.

use std::path::PathBuf;

use inf_formats::RequestKind;
use thiserror::Error;

/// Result type of the installation and resource loading code.
pub type Result<T> = std::result::Result<T, Error>;

/// Everything that can go wrong while loading the installation, a scene or its resources.
#[derive(Debug, Error)]
pub enum Error {
    /// A required resource file could not be read.
    #[error("cannot read required resource file {path}: {source}")]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    /// A resource file could not be read while loading a scene.
    #[error("loading resource file {path}: {source}")]
    LoadingRead {
        path: PathBuf,
        #[source]
        source: crate::loading_read::ResourceReadError,
    },
    /// A resource file has an invalid format.
    #[error("invalid resource file {path}: {source}")]
    Format {
        path: PathBuf,
        #[source]
        source: inf_formats::Error,
    },
    /// A handler section of a resource file is invalid.
    #[error("invalid handler {handler} in {path}: {source}")]
    Handler {
        path: PathBuf,
        handler: u8,
        #[source]
        source: Box<dyn std::error::Error + Send + Sync>,
    },
    /// The scene is not in the preload file.
    #[error("scene {level} is absent from PreLoad.dat")]
    UnknownScene { level: u8 },
    /// The preload file lists the scene twice.
    #[error("PreLoad.dat contains duplicate scene {level}")]
    DuplicateScene { level: u8 },
    /// A handler asks for a negative number of resources.
    #[error("scene {level} {phase:?} handler {handler} has negative request count {count}")]
    NegativeCount {
        level: u8,
        phase: RequestKind,
        handler: u8,
        count: i16,
    },
    #[error(
        "scene {level} {phase:?} handler {handler} local {local_index} has no valid global mapping"
    )]
    /// A local resource number maps to nothing valid.
    InvalidMapping {
        level: u8,
        phase: RequestKind,
        handler: u8,
        local_index: u16,
    },
    /// A resource maps to a game-wide number beyond the table size.
    #[error("scene {level} {phase:?} handler {handler} local {local_index} maps to global {global_index}, outside capacity {capacity}")]
    Capacity {
        level: u8,
        phase: RequestKind,
        handler: u8,
        local_index: u16,
        global_index: u16,
        capacity: u16,
    },
}

impl From<inf_formats::SceneTreeError> for Error {
    fn from(error: inf_formats::SceneTreeError) -> Self {
        match error {
            inf_formats::SceneTreeError::UnknownScene { level } => Self::UnknownScene { level },
            inf_formats::SceneTreeError::DuplicateScene { level } => Self::DuplicateScene { level },
        }
    }
}
