//! Screen-space presentation and editing controls for annotation documents.
//! Window positioning, desktop capture and output publication belong to the host.
mod canvas;
mod desktop;
mod labels;
mod pointer;
pub use pointer::pointer_style;
mod properties;
mod surface;
#[cfg(test)]
mod tests;
mod text_editor;
mod toolbar;
pub use canvas::{Canvas, CanvasEvent, FontState, Host};
pub use desktop::{DesktopEvent, DesktopPlane};
pub use lexift_annotation::{Editor, Key, Settings, Tool};
pub use surface::{AnnotationView, RecordingFrame, RecordingLayer, ViewEvent};
pub use text_editor::{EditInput, TextSurface};
pub use toolbar::{Action, DesktopAction, Toolbar, ToolbarEvent};
