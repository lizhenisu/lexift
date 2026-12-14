//! Short-lived context presented by one panel. Only a requested preview
//! can contain source text or pixels. Commands carry identity, never payloads.

use super::*;
use gpui_kit::{AnyEntity, RenderImage};
use lexift_commands::{Command, Intent, RegistrationError};

pub const PREVIEW: CommandId = CommandId::new("context.preview");
pub const ACQUIRE: CommandId = CommandId::new("context.acquire");

pub fn register(catalog: &mut Catalog) -> Result<(), RegistrationError> {
    catalog.register(
        Command::new(
            PREVIEW,
            "预览内容",
            "Preview content",
            "eye",
            Intent::KeepPanel,
        )
        .with_aliases(&[
            "预览",
            "yulan",
            "yulanneirong",
            "yl",
            "ylnr",
            "preview",
            "peek",
        ])
        .when(previewable),
    )?;
    catalog.register(
        Command::new(
            ACQUIRE,
            "获取选中文字",
            "Get selected text",
            "text-cursor-input",
            Intent::KeepPanel,
        )
        .with_aliases(&[
            "获取选区",
            "huoquxuanzhongwenzi",
            "hqxzwz",
            "hqxq",
            "get selection",
            "capture selection",
        ])
        .when(|source| matches!(source, Source::SelectionRequest(_))),
    )
}

pub(crate) fn previewable(source: Source) -> bool {
    matches!(
        source,
        Source::Selection(_) | Source::ClipboardText(_) | Source::ClipboardImage(_)
    )
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SourceInfo {
    Selection {
        revision: u64,
        characters: usize,
    },
    ClipboardText {
        version: u32,
        characters: usize,
    },
    ClipboardImage {
        version: u32,
        width: u32,
        height: u32,
    },
    Request(u64),
}

impl SourceInfo {
    pub fn source(self) -> Source {
        match self {
            Self::Selection { revision, .. } => Source::Selection(revision),
            Self::ClipboardText { version, .. } => Source::ClipboardText(version),
            Self::ClipboardImage { version, .. } => Source::ClipboardImage(version),
            Self::Request(id) => Source::SelectionRequest(id),
        }
    }

    pub(super) fn detail(self, language: Language) -> String {
        match self {
            Self::Selection { characters, .. } | Self::ClipboardText { characters, .. } => {
                match language {
                    Language::English if characters == 1 => "1 character".into(),
                    Language::English => format!("{characters} characters"),
                    Language::SimplifiedChinese => format!("{characters} 个字符"),
                }
            }
            Self::ClipboardImage { width, height, .. } => format!("{width} × {height}"),
            Self::Request(_) => String::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PanelRequest {
    pub target: Target,
    owner: gpui_kit::EntityId,
    serial: u64,
    interaction: u64,
}

pub enum Preview {
    Text { text: SharedString, clipped: bool },
    Image(Arc<RenderImage>),
    Statistics(lexift_tools::Statistics),
}

pub(super) struct Expanded {
    pub request: PanelRequest,
    pub content: Option<Preview>,
}

#[derive(Default)]
pub(super) struct ContextState {
    pub sources: Vec<SourceInfo>,
    pub owner: Option<AnyEntity>,
    pub expanded: Option<Expanded>,
    pub pending: Option<PanelRequest>,
    pub feedback: Option<Msg>,
    pub interacted: bool,
    pub interaction: u64,
    pub loading: bool,
    pub tab_held: bool,
    pub acquire_on_release: Option<Target>,
    pub keep_on_blur: bool,
    pub closing: bool,
    pub serial: u64,
}

impl ContextState {
    pub(super) fn busy(&self) -> bool {
        self.closing
            || self
                .pending
                .is_some_and(|p| !matches!(p.target.id, PREVIEW | lexift_tools::COUNT))
    }

    pub(super) fn interact(&mut self) {
        self.interacted = true;
        self.interaction = self.interaction.wrapping_add(1);
    }

    pub(super) fn retire_preview(&mut self, cx: &mut App) {
        if let Some(expanded) = self.expanded.take() {
            if self.pending == Some(expanded.request) {
                self.pending = None;
            }
            if let Some(Preview::Image(image)) = expanded.content {
                cx.drop_image(image, None);
            }
        }
    }
}

impl Panel {
    /// The controller must hold only a weak panel reference. This gives its
    /// tasks exactly the lifetime of the panel, even on external dismissal.
    pub fn attach_session(&mut self, owner: AnyEntity, cx: &mut Context<Self>) {
        self.context.owner = Some(owner);
        self.rebuild(false);
        cx.notify();
    }

    /// Access the per-window controller without a global window registry.
    pub fn session<T: 'static>(&self) -> Option<Entity<T>> {
        self.context.owner.clone()?.downcast::<T>().ok()
    }

    pub fn keep_on_blur(&self) -> bool {
        self.context.keep_on_blur
    }

    pub fn set_keep_on_blur(&mut self, keep: bool) {
        self.context.keep_on_blur = keep;
    }

    pub fn load_failed(&mut self, error: Msg, cx: &mut Context<Self>) {
        if !self.context.interacted && self.context.feedback.is_none() {
            self.context.feedback = Some(error);
            cx.notify();
        }
    }

    pub fn set_loading(&mut self, loading: bool, cx: &mut Context<Self>) {
        if self.context.loading != loading {
            self.context.loading = loading;
            cx.notify();
        }
    }

    pub fn set_sources(&mut self, sources: Vec<SourceInfo>, cx: &mut Context<Self>) {
        if self.context.sources == sources {
            return;
        }
        self.sync_query(cx);
        self.context.sources = sources;
        if self.input.read(cx).is_composing() {
            self.context.interact();
        }
        let preserve = self.context.interacted;
        self.rebuild(preserve);
        let obsolete = |request: PanelRequest| {
            !self
                .context
                .sources
                .iter()
                .any(|i| i.source() == request.target.source)
        };
        if self.context.pending.is_some_and(obsolete) {
            self.context.pending = None;
        }
        if self
            .context
            .expanded
            .as_ref()
            .is_some_and(|p| obsolete(p.request))
        {
            self.context.retire_preview(cx);
        }
        if self.results.selection_invalidated() {
            self.context.feedback = Some(Msg::SourceChanged);
        }
        cx.notify();
    }

    pub fn is_current(&self, request: PanelRequest) -> bool {
        self.context.pending == Some(request)
            && self
                .context
                .sources
                .iter()
                .any(|i| i.source() == request.target.source)
    }

    pub fn finish_preview(
        &mut self,
        request: PanelRequest,
        content: Preview,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.is_current(request) {
            return false;
        }
        let Some(expanded) = self
            .context
            .expanded
            .as_mut()
            .filter(|item| item.request == request)
        else {
            return false;
        };
        self.context.pending = None;
        expanded.content = Some(content);
        cx.notify();
        true
    }

    pub fn fail(&mut self, request: PanelRequest, message: Msg, cx: &mut Context<Self>) {
        if self.is_current(request) {
            if self
                .context
                .expanded
                .as_ref()
                .is_some_and(|item| item.request == request)
            {
                self.context.retire_preview(cx);
            }
            self.context.pending = None;
            self.context.feedback = Some(message);
            cx.notify();
        }
    }

    pub fn stale(&mut self, request: PanelRequest, cx: &mut Context<Self>) {
        if self.is_current(request) {
            self.fail(request, Msg::SourceChanged, cx);
            self.context.retire_preview(cx);
            self.results.clear_selection();
        }
    }

    pub fn finish_action(&mut self, request: PanelRequest, cx: &mut Context<Self>) -> bool {
        if !self.is_current(request) {
            return false;
        }
        self.context.pending = None;
        self.context.feedback = None;
        cx.notify();
        true
    }

    pub fn commit_and_close(&mut self, request: PanelRequest, cx: &mut Context<Self>) -> bool {
        if self.finish_action(request, cx) {
            self.context.closing = true;
            return true;
        }
        false
    }

    /// The action finished, but its success notification could not be
    /// scheduled. Preserve editing and dismiss controls for this panel.
    pub fn dispatch_failed(&mut self, cx: &mut Context<Self>) {
        self.context.closing = false;
        cx.notify();
    }

    pub fn acquired(
        &mut self,
        request: PanelRequest,
        sources: Vec<SourceInfo>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.finish_action(request, cx) {
            if self.context.interaction == request.interaction
                && !self.input.read(cx).is_composing()
            {
                self.input.update(cx, |input, cx| input.clean(window, cx));
                self.applied_query = SharedString::default();
                self.context.interacted = false;
            }
            self.set_sources(sources, cx);
        }
    }

    pub(super) fn toggle_preview(&mut self, cx: &mut Context<Self>) {
        if self.context.busy() {
            return;
        }
        self.sync_query(cx);
        if self.context.expanded.is_some() {
            self.context.retire_preview(cx);
            cx.notify();
        } else if let Some(target) = self.results.selected()
            && previewable(target.source)
        {
            self.start_context(Target::new(PREVIEW, target.source), cx);
        }
    }

    pub(super) fn start_context(&mut self, target: Target, cx: &mut Context<Self>) {
        if target.id == PREVIEW
            && self
                .context
                .expanded
                .as_ref()
                .is_some_and(|p| p.request.target == target)
        {
            self.context.retire_preview(cx);
            cx.notify();
            return;
        }
        if self.context.busy()
            || !self
                .context
                .sources
                .iter()
                .any(|i| i.source() == target.source)
            || !self
                .catalog
                .get(target.id)
                .is_some_and(|c| c.is_available(target.source))
        {
            return;
        }
        self.context.interact();
        self.context.feedback = None;
        let inline = matches!(target.id, PREVIEW | lexift_tools::COUNT);
        if inline
            || self.context.expanded.as_ref().is_some_and(|expanded| {
                expanded.content.is_none() || expanded.request.target.source != target.source
            })
        {
            self.context.retire_preview(cx);
        }
        self.context.serial = self.context.serial.wrapping_add(1);
        let request = PanelRequest {
            target,
            owner: cx.entity_id(),
            serial: self.context.serial,
            interaction: self.context.interaction,
        };
        self.context.pending = Some(request);
        if inline {
            self.context.expanded = Some(Expanded {
                request,
                content: None,
            });
        }
        self.reveal_selection();
        cx.notify();
        cx.emit(PanelEvent::Context(request));
    }
}
