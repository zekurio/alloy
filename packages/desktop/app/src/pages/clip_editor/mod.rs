//! The clip editor (`LibraryCaptureEditorPage` for `/library/$captureId`
//! and `LibraryClipEditorPage` for `/library/clips/$clipId`).

mod capture;
mod clip;
mod shared;

use gpui_kit::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditorTarget {
    /// A capture in the local library, by capture id.
    Capture(String),
    /// A clip on the server, by clip id.
    Clip(String),
}

pub struct ClipEditorPage {
    view: AnyView,
}

impl ClipEditorPage {
    pub fn new(target: EditorTarget, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let view = match target {
            EditorTarget::Capture(id) => cx.new(|cx| capture::CaptureEditor::new(id, cx)).into(),
            EditorTarget::Clip(id) => cx.new(|cx| clip::ClipEditor::new(id, cx)).into(),
        };
        Self { view }
    }
}

impl Render for ClipEditorPage {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.view.clone())
    }
}
