//! Screen-space presentation and editing controls for annotation documents.
//! Window positioning, desktop capture and output publication belong to the host.
mod canvas;
mod labels;
mod properties;
mod surface;
#[cfg(test)]
mod tests;
mod toolbar;
pub use canvas::{Canvas, CanvasEvent, FontState, Host};
pub use lexift_annotation::{Editor, Key, Settings, Tool};
pub use surface::{AnnotationView, RecordingLayer, ViewEvent};
pub use toolbar::{Action, Toolbar, ToolbarEvent};
