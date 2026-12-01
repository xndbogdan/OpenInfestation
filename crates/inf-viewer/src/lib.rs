//! Part of the asset viewer: the library that holds its state and drawing code.
//!
//! Interactive, provenance-conscious workbench for raw Infestation assets.
//!
//! The viewer reads retail containers through `inf-formats`; it never depends
//! on generated extraction output. Models use recovered Handler-3 textures,
//! Handler-7 colors, culling, UVs, and a software depth buffer while retaining
//! explicit diagnostics for runtime-dependent geometry and lighting.

/// The application shell and event loop.
pub mod app;
/// The orbit camera.
pub mod camera;
mod capture_view;
mod captured_model;
/// The asset catalogue.
pub mod catalog;
/// Input handling.
pub mod input;
mod inspection_eye;
mod model_composite;
mod model_presentation;
/// Drawing of sprites, terrain and models.
pub mod render;
/// The interface widgets and layout.
pub mod ui;
mod view;
