use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, ClipboardItem, Context, ElementId, Entity, FocusHandle,
    Focusable, ImageSource, InteractiveElement as _, IntoElement, KeyBinding, ParentElement as _,
    PathPromptOptions, Render, ScrollStrategy, SharedString, StatefulInteractiveElement as _,
    Styled, Subscription, Task, UniformListScrollHandle, Window, actions, div, img, px,
    uniform_list,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_component::scroll::ScrollableElement as _;
use gpui_component::text::TextView;
use gpui_component::{ActiveTheme as _, Icon, Sizable as _};
use gpui_kit_assets::IconName;
use notify::{Event, RecursiveMode, Watcher};

use crate::api::ZeNotesApi;
use crate::models::{
    EditorViewMode, Note, NoteColor, NoteShare, SmartFilter, aggregate_tag_counts,
    append_media_markdown, extract_media_ids, parse_tags_csv,
};
use crate::omarchy_theme::{OmarchyPalette, omarchy_watch_root};
use crate::storage::{LocalStore, SessionData, normalize_api_url};

actions!(
    zenotes,
    [
        NewNote,
        SaveNote,
        FocusSearch,
        CycleEditorMode,
        SyncNotes,
        ToggleSidebar,
        ToggleFocusMode,
        TogglePin,
        ToggleHelp,
        DismissOverlay,
        SelectPrevNote,
        SelectNextNote,
        QuitApp,
    ]
);

pub fn register_keybindings(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-n", NewNote, None),
        KeyBinding::new("ctrl-s", SaveNote, None),
        KeyBinding::new("ctrl-k", FocusSearch, None),
        KeyBinding::new("ctrl-f", FocusSearch, None),
        KeyBinding::new("ctrl-p", CycleEditorMode, None),
        KeyBinding::new("ctrl-r", SyncNotes, None),
        KeyBinding::new("ctrl-b", ToggleSidebar, None),
        KeyBinding::new("ctrl-\\", ToggleFocusMode, None),
        KeyBinding::new("ctrl-shift-p", TogglePin, None),
        KeyBinding::new("ctrl-/", ToggleHelp, None),
        KeyBinding::new("f1", ToggleHelp, None),
        KeyBinding::new("escape", DismissOverlay, None),
        KeyBinding::new("alt-up", SelectPrevNote, None),
        KeyBinding::new("alt-down", SelectNextNote, None),
        KeyBinding::new("ctrl-q", QuitApp, None),
    ]);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AuthTab {
    SignIn,
    Register,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum SaveState {
    Clean,
    Dirty,
    Saving,
    Saved,
    Error(String),
}

pub struct ZeNotesApp {
    focus_handle: FocusHandle,
    store: LocalStore,
    session: SessionData,
    palette: OmarchyPalette,

    // Auth state
    auth_tab: AuthTab,
    auth_busy: bool,
    auth_error: Option<String>,
    api_url_input: Entity<InputState>,
    username_input: Entity<InputState>,
    email_input: Entity<InputState>,
    password_input: Entity<InputState>,

    // Notes & precomputed view indices (O(1) virtualized list rendering for 2,500+ notes)
    notes: Vec<Note>,
    filtered_indices: Vec<usize>,
    cached_tags: Vec<(String, usize)>,
    cached_pinned_count: usize,
    cached_media_count: usize,
    list_scroll_handle: UniformListScrollHandle,

    selected_note_id: Option<String>,
    smart_filter: SmartFilter,
    color_filter: Option<NoteColor>,
    tag_filter: Option<String>,
    sidebar_open: bool,
    focus_mode: bool,
    editor_mode: EditorViewMode,
    show_note_menu: bool,
    show_help: bool,
    lightbox_image: Option<PathBuf>,
    confirm_delete_id: Option<String>,

    // Active editor fields
    search_input: Entity<InputState>,
    title_input: Entity<InputState>,
    tags_input: Entity<InputState>,
    body_input: Entity<TextareaState>,
    draft_color: NoteColor,
    draft_pinned: bool,
    suppress_editor_events: bool,

    // Sync / Save / Share / AI / Toast state
    syncing: bool,
    sync_progress: Option<(usize, usize)>,
    uploading_media: bool,
    analyzing: bool,
    save_state: SaveState,
    toast: Option<(String, bool)>,
    toast_task: Option<Task<()>>,
    share_info: Option<NoteShare>,
    autosave_task: Option<Task<()>>,
    sync_task: Option<Task<()>>,

    // Media cache lookup (note_id:media_id -> local cached path)
    media_paths: Arc<RwLock<HashMap<String, PathBuf>>>,
    media_fetching: HashSet<String>,

    _subscriptions: Vec<Subscription>,
    _theme_watcher_task: Option<Task<()>>,
}

impl Focusable for ZeNotesApp {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl ZeNotesApp {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let store = LocalStore::new();
        let session = store.load_session();
        let cached_notes = if session.user.is_some() {
            store.load_cached_notes()
        } else {
            Vec::new()
        };
        let palette = OmarchyPalette::load_from_system();

        let initial_editor_mode = EditorViewMode::Edit;

        let api_url_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder("https://api.zenotes.site/api");
            state.set_value(session.api_base_url.clone(), window, cx);
            state
        });
        let username_input = cx.new(|cx| InputState::new(window, cx).placeholder("Username or email"));
        let email_input = cx.new(|cx| InputState::new(window, cx).placeholder("Email"));
        let password_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Password")
                .masked(true)
        });

        let search_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Search… (Ctrl+K)")
                .clean_on_escape()
        });
        let title_input = cx.new(|cx| InputState::new(window, cx).placeholder("Untitled note"));
        let tags_input = cx.new(|cx| InputState::new(window, cx).placeholder("Add tags, comma separated…"));
        let body_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("Write Markdown… Attach images from the toolbar.")
                .soft_wrap(true)
        });

        let mut subscriptions = Vec::new();
        subscriptions.push(cx.subscribe_in(&password_input, window, |this, _, ev, window, cx| {
            if matches!(ev, InputEvent::PressEnter { .. }) && this.session.user.is_none() {
                this.submit_auth(window, cx);
            }
        }));
        subscriptions.push(cx.subscribe_in(&search_input, window, |this, _, ev, _window, cx| {
            if matches!(ev, InputEvent::Change) {
                this.confirm_delete_id = None;
                this.rebuild_filtered_indices(cx);
                cx.notify();
            }
        }));
        subscriptions.push(cx.subscribe_in(&title_input, window, |this, _, ev, _window, cx| {
            if matches!(ev, InputEvent::Change) && !this.suppress_editor_events {
                this.mark_dirty_and_schedule_autosave(cx);
            }
        }));
        subscriptions.push(cx.subscribe_in(&tags_input, window, |this, _, ev, _window, cx| {
            if matches!(ev, InputEvent::Change) && !this.suppress_editor_events {
                this.mark_dirty_and_schedule_autosave(cx);
            }
        }));
        subscriptions.push(cx.subscribe_in(&body_input, window, |this, _, ev, _window, cx| {
            if matches!(ev, InputEvent::Change) && !this.suppress_editor_events {
                this.mark_dirty_and_schedule_autosave(cx);
            }
        }));

        let mut app = Self {
            focus_handle: cx.focus_handle(),
            store,
            session,
            palette,
            auth_tab: AuthTab::SignIn,
            auth_busy: false,
            auth_error: None,
            api_url_input,
            username_input,
            email_input,
            password_input,
            notes: cached_notes,
            filtered_indices: Vec::new(),
            cached_tags: Vec::new(),
            cached_pinned_count: 0,
            cached_media_count: 0,
            list_scroll_handle: UniformListScrollHandle::new(),
            selected_note_id: None,
            smart_filter: SmartFilter::All,
            color_filter: None,
            tag_filter: None,
            sidebar_open: true,
            focus_mode: false,
            editor_mode: initial_editor_mode,
            show_note_menu: false,
            show_help: false,
            lightbox_image: None,
            confirm_delete_id: None,
            search_input,
            title_input,
            tags_input,
            body_input,
            draft_color: NoteColor::White,
            draft_pinned: false,
            suppress_editor_events: false,
            syncing: false,
            sync_progress: None,
            uploading_media: false,
            analyzing: false,
            save_state: SaveState::Clean,
            toast: None,
            toast_task: None,
            share_info: None,
            autosave_task: None,
            sync_task: None,
            media_paths: Arc::new(RwLock::new(HashMap::new())),
            media_fetching: HashSet::new(),
            _subscriptions: subscriptions,
            _theme_watcher_task: None,
        };

        app.rebuild_all_caches(cx);
        app.start_omarchy_theme_watcher(cx);

        if app.session.user.is_some() {
            if let Some(first_id) = app.first_visible_note_id() {
                app.select_note(&first_id, window, cx);
            }
            app.verify_session_and_sync(window, cx);
        } else {
            app.username_input
                .update(cx, |input, cx| input.focus(window, cx));
        }

        app
    }

    fn api(&self) -> ZeNotesApi {
        let token = self.session.user.as_ref().and_then(|u| u.token.clone());
        ZeNotesApi::new(&self.session.api_base_url, token)
    }

    fn rebuild_all_caches(&mut self, cx: &App) {
        self.cached_pinned_count = self.notes.iter().filter(|n| n.pinned).count();
        self.cached_media_count = self.notes.iter().filter(|n| n.has_media()).count();
        self.cached_tags = aggregate_tag_counts(&self.notes);
        self.rebuild_filtered_indices(cx);
    }

    fn rebuild_filtered_indices(&mut self, cx: &App) {
        let query = self.search_input.read(cx).value();
        let q = query.trim().to_ascii_lowercase();
        let smart = self.smart_filter;
        let color_filter = self.color_filter;
        let tag_filter = self.tag_filter.as_deref();

        let mut indices: Vec<usize> = self
            .notes
            .iter()
            .enumerate()
            .filter(|(_, n)| match smart {
                SmartFilter::All => true,
                SmartFilter::Pinned => n.pinned,
                SmartFilter::WithMedia => n.has_media(),
            })
            .filter(|(_, n)| color_filter.is_none_or(|c| n.note_color() == c))
            .filter(|(_, n)| {
                tag_filter.is_none_or(|tf| n.tags.iter().any(|t| t.eq_ignore_ascii_case(tf)))
            })
            .filter(|(_, n)| {
                if q.is_empty() {
                    return true;
                }
                let title_hit = n
                    .title
                    .as_deref()
                    .is_some_and(|t| t.to_ascii_lowercase().contains(&q));
                let content_hit = n.content.to_ascii_lowercase().contains(&q);
                let tag_hit = n.tags.iter().any(|t| t.to_ascii_lowercase().contains(&q));
                title_hit || content_hit || tag_hit
            })
            .map(|(i, _)| i)
            .collect();

        indices.sort_by(|&a, &b| {
            let na = &self.notes[a];
            let nb = &self.notes[b];
            nb.pinned
                .cmp(&na.pinned)
                .then_with(|| nb.updated_at.cmp(&na.updated_at))
                .then_with(|| na.position.cmp(&nb.position))
        });

        self.filtered_indices = indices;
    }

    fn first_visible_note_id(&self) -> Option<String> {
        self.filtered_indices
            .first()
            .and_then(|&idx| self.notes.get(idx))
            .map(|n| n.id.clone())
    }

    fn start_omarchy_theme_watcher(&mut self, cx: &mut Context<Self>) {
        let Some(watch_root) = omarchy_watch_root() else {
            return;
        };
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        std::thread::spawn(move || {
            let tx_cb = tx.clone();
            let Ok(mut watcher) = notify::recommended_watcher(move |res: notify::Result<Event>| {
                if res.is_ok() {
                    let _ = tx_cb.send(());
                }
            }) else {
                return;
            };
            if watcher.watch(&watch_root, RecursiveMode::Recursive).is_err() {
                return;
            }
            loop {
                std::thread::sleep(Duration::from_secs(3600));
            }
        });

        let task = cx.spawn(async move |this, cx| {
            Self::continue_theme_watch(this, rx, cx).await;
        });
        self._theme_watcher_task = Some(task);
    }

    async fn continue_theme_watch(
        this: gpui::WeakEntity<Self>,
        mut rx: std::sync::mpsc::Receiver<()>,
        cx: &mut gpui::AsyncApp,
    ) {
        loop {
            let (saw, returned_rx) = cx
                .background_executor()
                .spawn(async move {
                    std::thread::sleep(Duration::from_millis(500));
                    let mut saw = false;
                    while rx.try_recv().is_ok() {
                        saw = true;
                    }
                    (saw, rx)
                })
                .await;
            rx = returned_rx;
            if saw {
                let new_palette = OmarchyPalette::load_from_system();
                let updated = this.update(cx, |this, cx| {
                    if this.palette != new_palette {
                        this.palette = new_palette.clone();
                        new_palette.apply_to_gpui_theme(cx);
                        cx.refresh_windows();
                        cx.notify();
                    }
                });
                if updated.is_err() {
                    break;
                }
            }
        }
    }

    fn show_toast(&mut self, msg: impl Into<String>, is_error: bool, cx: &mut Context<Self>) {
        self.toast = Some((msg.into(), is_error));
        cx.notify();

        let duration = if is_error {
            Duration::from_secs(6)
        } else {
            Duration::from_secs(3)
        };
        self.toast_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(duration).await;
            let _ = this.update(cx, |this, cx| {
                this.toast = None;
                cx.notify();
            });
        }));
    }

    fn clear_toast(&mut self, cx: &mut Context<Self>) {
        self.toast = None;
        self.toast_task = None;
        cx.notify();
    }

    fn select_note(&mut self, note_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_note_id.as_deref() == Some(note_id) {
            return;
        }
        if matches!(self.save_state, SaveState::Dirty) {
            self.save_current_note(cx);
        }
        self.confirm_delete_id = None;
        self.show_note_menu = false;
        self.share_info = None;
        self.lightbox_image = None;

        let Some(note) = self.notes.iter().find(|n| n.id == note_id).cloned() else {
            return;
        };
        self.selected_note_id = Some(note.id.clone());
        self.load_note_into_editor(&note, window, cx);
        self.prefetch_note_media(&note, cx);
        self.fetch_share_for_selected(&note.id, cx);
        cx.notify();
    }

    fn load_note_into_editor(&mut self, note: &Note, window: &mut Window, cx: &mut Context<Self>) {
        self.suppress_editor_events = true;
        let title = note.title.clone().unwrap_or_default();
        let tags_str = note.tags.join(", ");
        let content = note.content.clone();

        self.title_input
            .update(cx, |input, cx| input.set_value(title, window, cx));
        self.tags_input
            .update(cx, |input, cx| input.set_value(tags_str, window, cx));
        self.body_input
            .update(cx, |input, cx| input.set_value(content, window, cx));

        self.draft_color = note.note_color();
        self.draft_pinned = note.pinned;
        self.save_state = SaveState::Clean;
        self.suppress_editor_events = false;
    }

    fn mark_dirty_and_schedule_autosave(&mut self, cx: &mut Context<Self>) {
        if self.selected_note_id.is_none() {
            return;
        }
        self.save_state = SaveState::Dirty;
        cx.notify();

        self.autosave_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(1200))
                .await;
            let _ = this.update(cx, |this, cx| {
                if matches!(this.save_state, SaveState::Dirty) {
                    this.save_current_note(cx);
                }
            });
        }));
    }

    fn prefetch_note_media(&mut self, note: &Note, cx: &mut Context<Self>) {
        let ids = note.embedded_media_ids();
        if ids.is_empty() {
            return;
        }
        let note_id = note.id.clone();
        let api = self.api();
        let store = self.store.clone();
        let media_map = self.media_paths.clone();

        for media_id in ids {
            let key = format!("{note_id}:{media_id}");
            if let Some(existing) = store.find_cached_media(&note_id, &media_id) {
                if let Ok(mut guard) = media_map.write() {
                    guard.insert(key, existing);
                }
                continue;
            }
            if !self.media_fetching.insert(key.clone()) {
                continue;
            }
            let api_c = api.clone();
            let store_c = store.clone();
            let media_map_c = media_map.clone();
            let note_id_c = note_id.clone();
            let media_id_c = media_id.clone();
            let key_c = key.clone();

            cx.spawn(async move |this, cx| {
                let result = cx
                    .background_executor()
                    .spawn(async move {
                        let (bytes, ct) = api_c.download_note_media(&note_id_c, &media_id_c)?;
                        store_c.save_cached_media(&note_id_c, &media_id_c, ct.as_deref(), &bytes)
                    })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.media_fetching.remove(&key_c);
                    if let Ok(path) = result {
                        if let Ok(mut guard) = media_map_c.write() {
                            guard.insert(key_c, path);
                        }
                        cx.notify();
                    }
                });
            })
            .detach();
        }
    }

    fn fetch_share_for_selected(&mut self, note_id: &str, cx: &mut Context<Self>) {
        let api = self.api();
        let target_id = note_id.to_string();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { api.fetch_note_share(&target_id) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Ok(share) = res {
                    this.share_info = share;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Authenticate immediately, enter workspace on success, and stream notes
    /// page-by-page in the background so accounts with thousands of notes open instantly.
    fn submit_auth(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.auth_busy {
            return;
        }
        let api_url = normalize_api_url(&self.api_url_input.read(cx).value());
        let username = self.username_input.read(cx).value().trim().to_string();
        let email = self.email_input.read(cx).value().trim().to_string();
        let password = self.password_input.read(cx).value().to_string();

        if username.is_empty() || password.is_empty() {
            self.auth_error = Some("Username and password are required.".into());
            cx.notify();
            return;
        }
        if self.auth_tab == AuthTab::Register && email.is_empty() {
            self.auth_error = Some("Email is required for registration.".into());
            cx.notify();
            return;
        }

        self.session.api_base_url = api_url.clone();
        self.auth_busy = true;
        self.auth_error = None;
        let tab = self.auth_tab;
        cx.notify();

        let api = ZeNotesApi::new(&api_url, None);
        let store = self.store.clone();
        let window_handle = window.window_handle();

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let user = match tab {
                        AuthTab::SignIn => api.login(&username, &password)?,
                        AuthTab::Register => api.register(&username, &email, &password)?,
                    };
                    let session = SessionData {
                        api_base_url: api_url,
                        user: Some(user),
                    };
                    let _ = store.save_session(&session);
                    Ok::<SessionData, anyhow::Error>(session)
                })
                .await;

            let _ = cx.update_window(window_handle, |_, window, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.auth_busy = false;
                    match result {
                        Ok(session) => {
                            this.session = session;
                            this.auth_error = None;
                            this.password_input
                                .update(cx, |i, cx| i.set_value("", window, cx));
                            this.show_toast("Signed in — syncing notes…", false, cx);
                            this.start_progressive_sync(window, cx);
                        }
                        Err(e) => {
                            this.auth_error = Some(e.to_string());
                        }
                    }
                    cx.notify();
                });
            });
        })
        .detach();
    }

    fn verify_session_and_sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.syncing || self.session.user.is_none() {
            return;
        }
        let api = self.api();
        let store = self.store.clone();
        let api_url = self.session.api_base_url.clone();
        let window_handle = window.window_handle();

        self.syncing = true;
        cx.notify();

        self.sync_task = Some(cx.spawn(async move |this, cx| {
            let me_res = cx
                .background_executor()
                .spawn(async move { api.fetch_me() })
                .await;

            let authed_user = match me_res {
                Ok(Some(user)) => {
                    let session = SessionData {
                        api_base_url: api_url.clone(),
                        user: Some(user.clone()),
                    };
                    let _ = store.save_session(&session);
                    user
                }
                Ok(None) => {
                    let _ = cx.update_window(window_handle, |_, _window, cx| {
                        let _ = this.update(cx, |this, cx| {
                            this.syncing = false;
                            this.sync_progress = None;
                            this.session.user = None;
                            let _ = this.store.save_session(&this.session);
                            this.notes.clear();
                            this.rebuild_all_caches(cx);
                            this.selected_note_id = None;
                            this.auth_error =
                                Some("Session expired. Please sign in again.".into());
                            cx.notify();
                        });
                    });
                    return;
                }
                Err(e) => {
                    let _ = cx.update_window(window_handle, |_, _window, cx| {
                        let _ = this.update(cx, |this, cx| {
                            this.syncing = false;
                            this.sync_progress = None;
                            this.show_toast(
                                format!("Offline (showing cached notes): {e}"),
                                true,
                                cx,
                            );
                        });
                    });
                    return;
                }
            };

            let _ = cx.update_window(window_handle, |_, window, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.session.user = Some(authed_user);
                    this.syncing = false;
                    this.start_progressive_sync(window, cx);
                });
            });
        }));
    }

    /// Streams notes page-by-page (50 per page) so Page 1 renders immediately and
    /// large libraries (2,500+ notes) stay completely responsive during sync.
    fn start_progressive_sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.syncing || self.session.user.is_none() {
            return;
        }
        self.syncing = true;
        self.sync_progress = None;
        cx.notify();

        let api = self.api();
        let store = self.store.clone();
        let window_handle = window.window_handle();

        self.sync_task = Some(cx.spawn(async move |this, cx| {
            let page_size = 50usize;
            let mut accumulated: Vec<Note> = Vec::new();
            let mut page = 1usize;

            loop {
                let api_c = api.clone();
                let page_res = cx
                    .background_executor()
                    .spawn(async move { api_c.fetch_notes_page(page, page_size) })
                    .await;

                match page_res {
                    Ok(data) => {
                        let empty = data.notes.is_empty();
                        let total = data.total.max(accumulated.len() + data.notes.len());
                        let total_pages = data.total_pages;
                        accumulated.extend(data.notes);
                        let is_last = page >= total_pages || empty;
                        let loaded = accumulated.len();

                        // Update UI on page 1, every 4 pages, and on the final page to keep
                        // redraw overhead negligible while showing smooth progress.
                        if page == 1 || page % 4 == 0 || is_last {
                            let snapshot = accumulated.clone();
                            let store_c = store.clone();
                            if is_last || page == 1 {
                                let snap_save = snapshot.clone();
                                cx.background_executor()
                                    .spawn(async move {
                                        let _ = store_c.save_cached_notes(&snap_save);
                                    })
                                    .detach();
                            }

                            let keep_going = cx
                                .update_window(window_handle, |_, window, cx| {
                                    this.update(cx, |this, cx| {
                                        if this.session.user.is_none() {
                                            return false;
                                        }
                                        // Only replace notes once complete OR if local list is smaller
                                        // than the incoming prefix (first login / fresh cache).
                                        if is_last || this.notes.len() < snapshot.len() {
                                            this.notes = snapshot;
                                            this.rebuild_all_caches(cx);
                                        }
                                        this.sync_progress = if is_last {
                                            None
                                        } else {
                                            Some((loaded, total))
                                        };
                                        if is_last {
                                            this.syncing = false;
                                        }

                                        if let Some(sel) = this.selected_note_id.clone() {
                                            if is_last {
                                                if let Some(updated) =
                                                    this.notes.iter().find(|n| n.id == sel).cloned()
                                                {
                                                    if !matches!(this.save_state, SaveState::Dirty) {
                                                        this.load_note_into_editor(
                                                            &updated, window, cx,
                                                        );
                                                    }
                                                    this.prefetch_note_media(&updated, cx);
                                                } else if let Some(first) =
                                                    this.first_visible_note_id()
                                                {
                                                    this.selected_note_id = None;
                                                    this.select_note(&first, window, cx);
                                                } else {
                                                    this.selected_note_id = None;
                                                }
                                            }
                                        } else if let Some(first) = this.first_visible_note_id() {
                                            this.select_note(&first, window, cx);
                                        }

                                        if is_last {
                                            this.show_toast(
                                                format!("Synced {} notes", this.notes.len()),
                                                false,
                                                cx,
                                            );
                                        }
                                        cx.notify();
                                        true
                                    })
                                    .unwrap_or(false)
                                })
                                .unwrap_or(false);

                            if !keep_going {
                                break;
                            }
                        } else {
                            let _ = this.update(cx, |this, cx| {
                                this.sync_progress = Some((loaded, total));
                                cx.notify();
                            });
                        }

                        if is_last {
                            break;
                        }
                        page += 1;
                    }
                    Err(e) => {
                        let _ = cx.update_window(window_handle, |_, _window, cx| {
                            let _ = this.update(cx, |this, cx| {
                                this.syncing = false;
                                this.sync_progress = None;
                                if !accumulated.is_empty() && this.notes.len() < accumulated.len() {
                                    this.notes = accumulated.clone();
                                    let _ = store.save_cached_notes(&this.notes);
                                    this.rebuild_all_caches(cx);
                                }
                                this.show_toast(format!("Sync interrupted: {e}"), true, cx);
                            });
                        });
                        break;
                    }
                }
            }
        }));
    }

    fn sign_out(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let api = self.api();
        cx.background_executor()
            .spawn(async move {
                api.logout();
            })
            .detach();

        self.sync_task = None;
        self.syncing = false;
        self.sync_progress = None;
        self.session.user = None;
        let _ = self.store.save_session(&self.session);
        self.store.clear_cached_notes();
        self.notes.clear();
        self.rebuild_all_caches(cx);
        self.selected_note_id = None;
        self.share_info = None;
        self.toast = None;
        self.lightbox_image = None;
        self.save_state = SaveState::Clean;
        self.username_input
            .update(cx, |i, cx| i.focus(window, cx));
        cx.notify();
    }

    fn create_new_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.session.user.is_none() {
            return;
        }
        if matches!(self.save_state, SaveState::Dirty) {
            self.save_current_note(cx);
        }

        let api = self.api();
        let store = self.store.clone();
        let color = self.color_filter.unwrap_or(NoteColor::White);
        let tags: Vec<String> = self.tag_filter.iter().cloned().collect();
        let pinned = matches!(self.smart_filter, SmartFilter::Pinned);
        let window_handle = window.window_handle();

        self.save_state = SaveState::Saving;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { api.create_note(None, "", color, &tags, pinned) })
                .await;

            let _ = cx.update_window(window_handle, |_, window, cx| {
                let _ = this.update(cx, |this, cx| match result {
                    Ok(note) => {
                        let new_id = note.id.clone();
                        this.notes.insert(0, note);
                        this.rebuild_all_caches(cx);
                        let _ = store.save_cached_notes(&this.notes);
                        this.selected_note_id = None;
                        this.select_note(&new_id, window, cx);
                        this.list_scroll_handle
                            .scroll_to_item(0, ScrollStrategy::Top);
                        this.title_input
                            .update(cx, |i, cx| i.focus(window, cx));
                        this.save_state = SaveState::Saved;
                        cx.notify();
                    }
                    Err(e) => {
                        this.save_state = SaveState::Error(e.to_string());
                        this.show_toast(format!("Could not create note: {e}"), true, cx);
                    }
                });
            });
        })
        .detach();
    }

    fn save_current_note(&mut self, cx: &mut Context<Self>) {
        let Some(note_id) = self.selected_note_id.clone() else {
            return;
        };
        let title_raw = self.title_input.read(cx).value().to_string();
        let title = if title_raw.trim().is_empty() {
            None
        } else {
            Some(title_raw.trim().to_string())
        };
        let content = self.body_input.read(cx).value().to_string();
        let tags = parse_tags_csv(&self.tags_input.read(cx).value());
        let color = self.draft_color;
        let pinned = self.draft_pinned;

        if let Some(existing) = self.notes.iter_mut().find(|n| n.id == note_id) {
            existing.title = title.clone();
            existing.content = content.clone();
            existing.color = color.api_value().to_string();
            existing.tags = tags.clone();
            existing.pinned = pinned;
        }
        self.rebuild_all_caches(cx);
        let notes_for_cache = self.notes.clone();
        let store_cache = self.store.clone();
        cx.background_executor()
            .spawn(async move {
                let _ = store_cache.save_cached_notes(&notes_for_cache);
            })
            .detach();

        self.save_state = SaveState::Saving;
        cx.notify();

        let api = self.api();
        let store = self.store.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    api.update_note(&note_id, title.as_deref(), &content, color, &tags, pinned)
                })
                .await;

            let _ = this.update(cx, |this, cx| match result {
                Ok(updated) => {
                    if let Some(slot) = this.notes.iter_mut().find(|n| n.id == updated.id) {
                        *slot = updated;
                    }
                    this.rebuild_all_caches(cx);
                    let snap = this.notes.clone();
                    let store_c = store.clone();
                    cx.background_executor()
                        .spawn(async move {
                            let _ = store_c.save_cached_notes(&snap);
                        })
                        .detach();
                    if matches!(this.save_state, SaveState::Saving) {
                        this.save_state = SaveState::Saved;
                    }
                    cx.notify();
                }
                Err(e) => {
                    this.save_state = SaveState::Error(e.to_string());
                    this.show_toast(format!("Save failed: {e}"), true, cx);
                }
            });
        })
        .detach();
    }

    fn delete_note_by_id(&mut self, note_id: String, window: &mut Window, cx: &mut Context<Self>) {
        let api = self.api();
        let store = self.store.clone();
        let window_handle = window.window_handle();

        self.notes.retain(|n| n.id != note_id);
        self.rebuild_all_caches(cx);
        let snap = self.notes.clone();
        cx.background_executor()
            .spawn(async move {
                let _ = store.save_cached_notes(&snap);
            })
            .detach();
        self.confirm_delete_id = None;

        if self.selected_note_id.as_deref() == Some(note_id.as_str()) {
            self.selected_note_id = None;
            if let Some(next_id) = self.first_visible_note_id() {
                self.select_note(&next_id, window, cx);
            }
        }
        self.show_toast("Note deleted", false, cx);

        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { api.delete_note(&note_id) })
                .await;
            let _ = cx.update_window(window_handle, |_, _window, cx| {
                let _ = this.update(cx, |this, cx| {
                    if let Err(e) = res {
                        this.show_toast(format!("Failed to delete on server: {e}"), true, cx);
                    }
                });
            });
        })
        .detach();
    }

    fn attach_image_via_portal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(note_id) = self.selected_note_id.clone() else {
            return;
        };
        if self.uploading_media {
            return;
        }
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Select image(s) to attach".into()),
        });
        let api = self.api();
        let store = self.store.clone();
        let media_map = self.media_paths.clone();
        let window_handle = window.window_handle();

        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = receiver.await else {
                return;
            };
            if paths.is_empty() {
                return;
            }
            let _ = this.update(cx, |this, cx| {
                this.uploading_media = true;
                this.show_toast("Uploading image(s)…", false, cx);
            });

            let uploaded = cx
                .background_executor()
                .spawn(async move {
                    let mut results = Vec::new();
                    for path in paths {
                        let bytes = fs::read(&path)?;
                        let ct = guess_image_mime(&path);
                        let media_id = api.upload_note_media(&note_id, bytes.clone(), ct)?;
                        let cached =
                            store.save_cached_media(&note_id, &media_id, Some(ct), &bytes)?;
                        let alt = path
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or("image")
                            .to_string();
                        results.push((media_id, alt, cached));
                    }
                    Ok::<Vec<(String, String, PathBuf)>, anyhow::Error>(results)
                })
                .await;

            let _ = cx.update_window(window_handle, |_, window, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.uploading_media = false;
                    match uploaded {
                        Ok(items) => {
                            let Some(active_id) = this.selected_note_id.clone() else {
                                return;
                            };
                            let mut body = this.body_input.read(cx).value().to_string();
                            for (media_id, alt, cached_path) in items {
                                if let Ok(mut guard) = media_map.write() {
                                    guard.insert(format!("{active_id}:{media_id}"), cached_path);
                                }
                                body = append_media_markdown(&body, &media_id, &alt);
                            }
                            this.suppress_editor_events = true;
                            this.body_input
                                .update(cx, |i, cx| i.set_value(body, window, cx));
                            this.suppress_editor_events = false;
                            this.save_current_note(cx);
                            this.show_toast("Image attached and saved", false, cx);
                        }
                        Err(e) => {
                            this.show_toast(format!("Image upload failed: {e}"), true, cx);
                        }
                    }
                    cx.notify();
                });
            });
        })
        .detach();
    }

    fn analyze_selected_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(note_id) = self.selected_note_id.clone() else {
            return;
        };
        if self.analyzing {
            return;
        }
        if matches!(self.save_state, SaveState::Dirty) {
            self.save_current_note(cx);
        }
        self.analyzing = true;
        self.show_toast("Running AI OCR & summary…", false, cx);

        let api = self.api();
        let store = self.store.clone();
        let window_handle = window.window_handle();

        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { api.analyze_note(&note_id) })
                .await;
            let _ = cx.update_window(window_handle, |_, window, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.analyzing = false;
                    match res {
                        Ok(data) => {
                            if let Some(updated) = data.note {
                                let is_selected =
                                    this.selected_note_id.as_deref() == Some(updated.id.as_str());
                                if let Some(slot) =
                                    this.notes.iter_mut().find(|n| n.id == updated.id)
                                {
                                    *slot = updated.clone();
                                }
                                this.rebuild_all_caches(cx);
                                let snap = this.notes.clone();
                                cx.background_executor()
                                    .spawn(async move {
                                        let _ = store.save_cached_notes(&snap);
                                    })
                                    .detach();
                                if is_selected {
                                    this.load_note_into_editor(&updated, window, cx);
                                }
                            }
                            this.show_toast("AI summary appended to note", false, cx);
                        }
                        Err(e) => {
                            this.show_toast(format!("AI analyze failed: {e}"), true, cx);
                        }
                    }
                    cx.notify();
                });
            });
        })
        .detach();
    }

    fn toggle_share_selected(&mut self, cx: &mut Context<Self>) {
        let Some(note_id) = self.selected_note_id.clone() else {
            return;
        };
        let next_public = !self.share_info.as_ref().is_some_and(|s| s.is_public);
        let api = self.api();

        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { api.toggle_share_note(&note_id, next_public) })
                .await;
            let _ = this.update(cx, |this, cx| match res {
                Ok(share) => {
                    if share.is_public {
                        let url = if share.share_url.starts_with("http") {
                            share.share_url.clone()
                        } else {
                            format!("https://zenotes.site{}", share.share_url)
                        };
                        cx.write_to_clipboard(ClipboardItem::new_string(url.clone()));
                        this.show_toast(format!("Public link copied: {url}"), false, cx);
                    } else {
                        this.show_toast("Public share disabled", false, cx);
                    }
                    this.share_info = Some(share);
                    cx.notify();
                }
                Err(e) => {
                    this.show_toast(format!("Share toggle failed: {e}"), true, cx);
                }
            });
        })
        .detach();
    }

    fn select_adjacent_note(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        if self.filtered_indices.is_empty() {
            return;
        }
        let current_pos = self.selected_note_id.as_deref().and_then(|id| {
            self.filtered_indices
                .iter()
                .position(|&idx| self.notes.get(idx).is_some_and(|n| n.id == id))
        });
        let max_idx = (self.filtered_indices.len() - 1) as isize;
        let next_pos = match current_pos {
            Some(i) => ((i as isize + delta).clamp(0, max_idx)) as usize,
            None => 0,
        };
        let note_idx = self.filtered_indices[next_pos];
        let target_id = self.notes[note_idx].id.clone();
        self.list_scroll_handle
            .scroll_to_item(next_pos, ScrollStrategy::Nearest);
        self.select_note(&target_id, window, cx);
    }

    fn render_auth_screen(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let radius = theme.radius;
        let is_register = self.auth_tab == AuthTab::Register;

        div()
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .flex()
            .items_center()
            .justify_center()
            .p_6()
            .child(
                div()
                    .w(px(420.))
                    .bg(theme.popover)
                    .border_1()
                    .border_color(theme.border)
                    .rounded(radius)
                    .p_6()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .size(px(36.))
                                    .rounded(radius)
                                    .bg(theme.primary)
                                    .text_color(theme.primary_foreground)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(Icon::new(IconName::StickyNote).size(px(20.))),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_lg()
                                            .font_weight(gpui::FontWeight::BOLD)
                                            .child("ZeNotes"),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child("Native Rust + GPUI Client for Omarchy"),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                Button::new("tab-signin")
                                    .label("Sign In")
                                    .flex_1()
                                    .when(!is_register, |b| b.primary())
                                    .when(is_register, |b| b.ghost())
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.auth_tab = AuthTab::SignIn;
                                        this.auth_error = None;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("tab-register")
                                    .label("Register")
                                    .flex_1()
                                    .when(is_register, |b| b.primary())
                                    .when(!is_register, |b| b.ghost())
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.auth_tab = AuthTab::Register;
                                        this.auth_error = None;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child("API Server"),
                            )
                            .child(Input::new(&self.api_url_input).small()),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child("Username or Email"),
                            )
                            .child(Input::new(&self.username_input)),
                    )
                    .when(is_register, |el| {
                        el.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child("Email"),
                                )
                                .child(Input::new(&self.email_input)),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child("Password"),
                            )
                            .child(Input::new(&self.password_input)),
                    )
                    .when_some(self.auth_error.clone(), |el, err| {
                        el.child(
                            div()
                                .p_2()
                                .rounded(radius)
                                .border_1()
                                .border_color(theme.danger)
                                .text_xs()
                                .text_color(theme.danger)
                                .child(err),
                        )
                    })
                    .child(
                        Button::new("auth-submit")
                            .primary()
                            .w_full()
                            .loading(self.auth_busy)
                            .label(if is_register {
                                "Create Account"
                            } else {
                                "Sign In"
                            })
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.submit_auth(window, cx);
                            })),
                    ),
            )
            .into_any_element()
    }

    fn render_top_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let mode = self.editor_mode;
        let sync_label = match (self.syncing, self.sync_progress) {
            (true, Some((done, total))) => format!("Syncing {done}/{total}…"),
            (true, None) => "Syncing…".to_string(),
            (false, _) => format!("{} notes", self.notes.len()),
        };

        div()
            .h(px(38.))
            .w_full()
            .px_2p5()
            .bg(theme.sidebar)
            .border_b_1()
            .border_color(theme.border)
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .min_w_0()
                    .child(
                        Button::new("toggle-sidebar")
                            .ghost()
                            .xsmall()
                            .icon(IconName::PanelLeft)
                            .tooltip("Toggle Sidebar (Ctrl+B)")
                            .on_click(cx.listener(|this, _, _, cx| {
                                if this.focus_mode {
                                    this.focus_mode = false;
                                    this.sidebar_open = true;
                                } else {
                                    this.sidebar_open = !this.sidebar_open;
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("toggle-focus")
                            .xsmall()
                            .icon(if self.focus_mode {
                                IconName::Minimize2
                            } else {
                                IconName::Maximize2
                            })
                            .when(self.focus_mode, |b| b.primary())
                            .when(!self.focus_mode, |b| b.ghost())
                            .tooltip("Focus Mode (Ctrl+\\)")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.focus_mode = !this.focus_mode;
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .pl_1()
                            .child(
                                div()
                                    .size(px(18.))
                                    .rounded(theme.radius)
                                    .bg(theme.primary)
                                    .text_color(theme.primary_foreground)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(Icon::new(IconName::StickyNote).size(px(11.))),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child("ZeNotes"),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .pl_1()
                            .truncate()
                            .child(sync_label),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .flex_shrink_0()
                    .child(
                        Button::new("mode-edit")
                            .xsmall()
                            .label("Edit")
                            .icon(IconName::Pencil)
                            .when(mode == EditorViewMode::Edit, |b| b.primary())
                            .when(mode != EditorViewMode::Edit, |b| b.ghost())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.editor_mode = EditorViewMode::Edit;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("mode-preview")
                            .xsmall()
                            .label("Preview")
                            .icon(IconName::Eye)
                            .when(mode == EditorViewMode::Preview, |b| b.primary())
                            .when(mode != EditorViewMode::Preview, |b| b.ghost())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.editor_mode = EditorViewMode::Preview;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("btn-sync")
                            .ghost()
                            .xsmall()
                            .icon(IconName::RefreshCw)
                            .loading(self.syncing)
                            .tooltip("Sync Notes (Ctrl+R)")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.start_progressive_sync(window, cx);
                            })),
                    ),
            )
    }

    fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let all_count = self.notes.len();
        let pinned_count = self.cached_pinned_count;
        let media_count = self.cached_media_count;
        let tags = self.cached_tags.clone();
        let username = self
            .session
            .user
            .as_ref()
            .map(|u| u.username.clone())
            .unwrap_or_default();

        let smart_item = |id: &'static str,
                          label: &'static str,
                          count: usize,
                          icon: IconName,
                          target: SmartFilter,
                          cx: &mut Context<Self>| {
            let active = self.smart_filter == target
                && self.color_filter.is_none()
                && self.tag_filter.is_none();
            div()
                .id(id)
                .px_2()
                .py_1p5()
                .rounded(theme.radius)
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_between()
                .text_xs()
                .when(active, |d| {
                    d.bg(theme.primary)
                        .text_color(theme.primary_foreground)
                        .font_weight(gpui::FontWeight::MEDIUM)
                })
                .when(!active, |d| {
                    d.text_color(theme.sidebar_foreground)
                        .hover(|s| s.bg(theme.sidebar_accent))
                })
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.smart_filter = target;
                    this.color_filter = None;
                    this.tag_filter = None;
                    this.rebuild_filtered_indices(cx);
                    this.list_scroll_handle
                        .scroll_to_item(0, ScrollStrategy::Top);
                    if let Some(first) = this.first_visible_note_id() {
                        this.select_note(&first, window, cx);
                    }
                    cx.notify();
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .child(Icon::new(icon).size(px(13.)))
                        .child(label),
                )
                .child(
                    div()
                        .opacity(if active { 0.9 } else { 0.65 })
                        .child(count.to_string()),
                )
        };

        div()
            .w(px(192.))
            .flex_shrink_0()
            .h_full()
            .bg(theme.sidebar)
            .border_r_1()
            .border_color(theme.border)
            .flex()
            .flex_col()
            .child(
                div().p_2p5().child(
                    Button::new("new-note-sidebar")
                        .primary()
                        .small()
                        .w_full()
                        .icon(IconName::Plus)
                        .label("New Note")
                        .tooltip("New Note (Ctrl+N)")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.create_new_note(window, cx);
                        })),
                ),
            )
            .child(
                div()
                    .flex_1()
                    .overflow_y_scrollbar()
                    .px_2()
                    .pb_3()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_0p5()
                            .child(smart_item(
                                "nav-all",
                                "All Notes",
                                all_count,
                                IconName::FileText,
                                SmartFilter::All,
                                cx,
                            ))
                            .child(smart_item(
                                "nav-pinned",
                                "Pinned",
                                pinned_count,
                                IconName::Pin,
                                SmartFilter::Pinned,
                                cx,
                            ))
                            .child(smart_item(
                                "nav-media",
                                "With Media",
                                media_count,
                                IconName::Image,
                                SmartFilter::WithMedia,
                                cx,
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1p5()
                            .px_1()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(theme.muted_foreground)
                                            .child("COLORS"),
                                    )
                                    .when(self.color_filter.is_some(), |el| {
                                        el.child(
                                            div()
                                                .id("clear-color-filter")
                                                .text_xs()
                                                .text_color(theme.link)
                                                .cursor_pointer()
                                                .child("Clear")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.color_filter = None;
                                                    this.rebuild_filtered_indices(cx);
                                                    cx.notify();
                                                })),
                                        )
                                    }),
                            )
                            .child(
                                div().flex().items_center().gap_1p5().children(
                                    NoteColor::ALL.into_iter().map(|c| {
                                        let active = self.color_filter == Some(c);
                                        div()
                                            .id(ElementId::Name(
                                                format!("filter-color-{}", c.api_value()).into(),
                                            ))
                                            .size(px(20.))
                                            .rounded(px(999.))
                                            .bg(c.swatch())
                                            .border_2()
                                            .border_color(if active {
                                                theme.primary
                                            } else {
                                                theme.border
                                            })
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.color_filter = if this.color_filter == Some(c)
                                                {
                                                    None
                                                } else {
                                                    Some(c)
                                                };
                                                this.rebuild_filtered_indices(cx);
                                                this.list_scroll_handle
                                                    .scroll_to_item(0, ScrollStrategy::Top);
                                                if let Some(first) = this.first_visible_note_id() {
                                                    this.select_note(&first, window, cx);
                                                }
                                                cx.notify();
                                            }))
                                    }),
                                ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .px_1()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(theme.muted_foreground)
                                            .child("TAGS"),
                                    )
                                    .when(self.tag_filter.is_some(), |el| {
                                        el.child(
                                            div()
                                                .id("clear-tag-filter")
                                                .text_xs()
                                                .text_color(theme.link)
                                                .cursor_pointer()
                                                .child("Clear")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.tag_filter = None;
                                                    this.rebuild_filtered_indices(cx);
                                                    cx.notify();
                                                })),
                                        )
                                    }),
                            )
                            .when(tags.is_empty(), |el| {
                                el.child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .px_1()
                                        .child("No tags yet"),
                                )
                            })
                            .children(tags.into_iter().map(|(tag, count)| {
                                let active = self
                                    .tag_filter
                                    .as_deref()
                                    .is_some_and(|t| t.eq_ignore_ascii_case(&tag));
                                let tag_click = tag.clone();
                                div()
                                    .id(ElementId::Name(format!("tag-filter-{tag}").into()))
                                    .px_2()
                                    .py_1()
                                    .rounded(theme.radius)
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .text_xs()
                                    .when(active, |d| {
                                        d.bg(theme.primary).text_color(theme.primary_foreground)
                                    })
                                    .when(!active, |d| {
                                        d.text_color(theme.sidebar_foreground)
                                            .hover(|s| s.bg(theme.sidebar_accent))
                                    })
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        let same = this
                                            .tag_filter
                                            .as_deref()
                                            .is_some_and(|t| t.eq_ignore_ascii_case(&tag_click));
                                        this.tag_filter =
                                            if same { None } else { Some(tag_click.clone()) };
                                        this.rebuild_filtered_indices(cx);
                                        this.list_scroll_handle
                                            .scroll_to_item(0, ScrollStrategy::Top);
                                        if let Some(first) = this.first_visible_note_id() {
                                            this.select_note(&first, window, cx);
                                        }
                                        cx.notify();
                                    }))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_1p5()
                                            .min_w_0()
                                            .overflow_hidden()
                                            .child(Icon::new(IconName::Tag).size(px(11.)))
                                            .child(div().truncate().child(tag)),
                                    )
                                    .child(div().opacity(0.65).child(count.to_string()))
                            })),
                    ),
            )
            .child(
                div()
                    .p_2()
                    .border_t_1()
                    .border_color(theme.border)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .min_w_0()
                            .overflow_hidden()
                            .child(Icon::new(IconName::Cloud).size(px(13.)))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .truncate()
                                    .child(format!("@{username}")),
                            ),
                    )
                    .child(
                        Button::new("btn-signout")
                            .ghost()
                            .xsmall()
                            .icon(IconName::LogOut)
                            .tooltip("Sign Out")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.sign_out(window, cx);
                            })),
                    ),
            )
    }

    fn render_note_list(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let count = self.filtered_indices.len();

        let list_body: AnyElement = if count == 0 {
            div()
                .flex_1()
                .py_10()
                .px_4()
                .text_center()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child("No matching notes.\nPress Ctrl+N to create one.")
                .into_any_element()
        } else {
            let list = uniform_list(
                "notes-virtual-list",
                count,
                cx.processor(|this, range: std::ops::Range<usize>, _window, cx| {
                    let theme = cx.theme().clone();
                    let is_dark = theme.is_dark();
                    let mut selection_bg = theme.primary;
                    selection_bg.a = if is_dark { 0.20 } else { 0.14 };

                    range
                        .filter_map(|row_ix| {
                            let note_idx = *this.filtered_indices.get(row_ix)?;
                            let note = this.notes.get(note_idx)?;
                            let is_selected =
                                this.selected_note_id.as_deref() == Some(note.id.as_str());
                            let note_id = note.id.clone();
                            let title = note.display_title();
                            let snippet = note.compact_snippet(88);
                            let date = note.short_date();
                            let color = note.note_color();
                            let has_media = note.has_media();
                            let pinned = note.pinned;
                            let tags: Vec<String> = note.tags.iter().take(2).cloned().collect();

                            let card_bg = if is_selected {
                                selection_bg
                            } else {
                                color.card_tint(is_dark).unwrap_or(theme.popover)
                            };
                            let accent_bar = if is_selected {
                                theme.primary
                            } else if color != NoteColor::White {
                                color.swatch()
                            } else {
                                theme.border
                            };

                            Some(
                                div()
                                    .id(ElementId::Name(format!("note-row-{row_ix}").into()))
                                    .w_full()
                                    .h(px(86.))
                                    .px_2()
                                    .py_1()
                                    .child(
                                        div()
                                            .id(ElementId::Name(
                                                format!("note-card-{row_ix}").into(),
                                            ))
                                            .size_full()
                                            .rounded(theme.radius)
                                            .bg(card_bg)
                                            .border_1()
                                            .border_color(if is_selected {
                                                theme.primary
                                            } else {
                                                theme.border
                                            })
                                            .overflow_hidden()
                                            .cursor_pointer()
                                            .hover(|s| {
                                                if is_selected {
                                                    s
                                                } else {
                                                    s.border_color(theme.primary)
                                                }
                                            })
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.select_note(&note_id, window, cx);
                                            }))
                                            .flex()
                                            .flex_row()
                                            .child(
                                                div()
                                                    .w(px(3.))
                                                    .h_full()
                                                    .bg(accent_bar)
                                                    .flex_shrink_0(),
                                            )
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .px_2p5()
                                                    .py_2()
                                                    .flex()
                                                    .flex_col()
                                                    .justify_between()
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .items_center()
                                                            .justify_between()
                                                            .gap_1p5()
                                                            .child(
                                                                div()
                                                                    .min_w_0()
                                                                    .flex_1()
                                                                    .text_sm()
                                                                    .font_weight(
                                                                        gpui::FontWeight::SEMIBOLD,
                                                                    )
                                                                    .truncate()
                                                                    .child(title),
                                                            )
                                                            .child(
                                                                div()
                                                                    .flex()
                                                                    .items_center()
                                                                    .gap_1()
                                                                    .flex_shrink_0()
                                                                    .when(has_media, |d| {
                                                                        d.child(
                                                                            Icon::new(
                                                                                IconName::Image,
                                                                            )
                                                                            .size(px(11.))
                                                                            .text_color(
                                                                                theme
                                                                                    .muted_foreground,
                                                                            ),
                                                                        )
                                                                    })
                                                                    .when(pinned, |d| {
                                                                        d.child(
                                                                            Icon::new(IconName::Pin)
                                                                                .size(px(11.))
                                                                                .text_color(
                                                                                    theme.primary,
                                                                                ),
                                                                        )
                                                                    }),
                                                            ),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(theme.muted_foreground)
                                                            .truncate()
                                                            .child(if snippet.is_empty() {
                                                                if has_media {
                                                                    "Image attachment".to_string()
                                                                } else {
                                                                    "Empty note".to_string()
                                                                }
                                                            } else {
                                                                snippet
                                                            }),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .items_center()
                                                            .justify_between()
                                                            .gap_1p5()
                                                            .child(
                                                                div()
                                                                    .flex()
                                                                    .items_center()
                                                                    .gap_1()
                                                                    .min_w_0()
                                                                    .overflow_hidden()
                                                                    .children(tags.into_iter().map(
                                                                        |t| {
                                                                            div()
                                                                                .px_1()
                                                                                .rounded(
                                                                                    theme.radius,
                                                                                )
                                                                                .bg(theme.muted)
                                                                                .text_xs()
                                                                                .text_color(
                                                                                    theme
                                                                                        .muted_foreground,
                                                                                )
                                                                                .truncate()
                                                                                .child(format!(
                                                                                    "#{t}"
                                                                                ))
                                                                        },
                                                                    )),
                                                            )
                                                            .child(
                                                                div()
                                                                    .text_xs()
                                                                    .text_color(
                                                                        theme.muted_foreground,
                                                                    )
                                                                    .flex_shrink_0()
                                                                    .child(date),
                                                            ),
                                                    ),
                                            ),
                                    ),
                            )
                        })
                        .collect()
                }),
            )
            .track_scroll(&self.list_scroll_handle)
            .size_full();

            div()
                .flex_1()
                .min_h_0()
                .relative()
                .child(list)
                .vertical_scrollbar(&self.list_scroll_handle)
                .into_any_element()
        };

        div()
            .w(px(272.))
            .flex_shrink_0()
            .h_full()
            .bg(theme.background)
            .border_r_1()
            .border_color(theme.border)
            .flex()
            .flex_col()
            .child(
                div()
                    .p_2()
                    .border_b_1()
                    .border_color(theme.border)
                    .child(Input::new(&self.search_input).small().cleanable(true)),
            )
            .child(list_body)
    }

    fn render_editor_pane(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let Some(note_id) = self.selected_note_id.clone() else {
            return div()
                .flex_1()
                .min_w_0()
                .h_full()
                .bg(theme.background)
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_3()
                .child(
                    Icon::new(IconName::Notebook)
                        .size(px(36.))
                        .text_color(theme.muted_foreground),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child("Select a note or press Ctrl+N"),
                )
                .child(
                    Button::new("empty-new-note")
                        .primary()
                        .small()
                        .icon(IconName::Plus)
                        .label("New Note")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.create_new_note(window, cx);
                        })),
                )
                .into_any_element();
        };

        let is_shared = self.share_info.as_ref().is_some_and(|s| s.is_public);
        let confirming_delete = self.confirm_delete_id.as_deref() == Some(note_id.as_str());
        let body_text = self.body_input.read(cx).value();
        let media_ids = extract_media_ids(&body_text);
        let media_map_snapshot: HashMap<String, PathBuf> = self
            .media_paths
            .read()
            .map(|m| m.clone())
            .unwrap_or_default();

        let save_badge: Option<(&'static str, bool)> = match &self.save_state {
            SaveState::Dirty => Some(("Unsaved", false)),
            SaveState::Saving => Some(("Saving…", false)),
            SaveState::Error(_) => Some(("Save failed", true)),
            SaveState::Clean | SaveState::Saved => None,
        };

        let editor_surface: AnyElement = match self.editor_mode {
            EditorViewMode::Edit => div()
                .flex_1()
                .min_h_0()
                .min_w_0()
                .overflow_hidden()
                .px_5()
                .py_4()
                .child(Textarea::new(&self.body_input).h_full().appearance(false))
                .into_any_element(),
            EditorViewMode::Preview => {
                let note_id_for_resolver = note_id.clone();
                let map_for_resolver = self.media_paths.clone();
                let preview_md: SharedString = body_text.clone();

                div()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .overflow_hidden()
                    .bg(theme.background)
                    .child(
                        div()
                            .size_full()
                            .overflow_y_scrollbar()
                            .px_5()
                            .py_4()
                            .child(
                                TextView::markdown("md-preview-full", preview_md)
                                    .w_full()
                                    .selectable(true)
                                    .image_source(move |uri| {
                                        let raw = uri.as_ref();
                                        if let Some(media_id) = raw
                                            .strip_prefix("zenotes:media:")
                                            .or_else(|| raw.strip_prefix("mynotes:media:"))
                                        {
                                            let key = format!("{note_id_for_resolver}:{media_id}");
                                            if let Ok(guard) = map_for_resolver.read()
                                                && let Some(path) = guard.get(&key)
                                            {
                                                return ImageSource::from(path.clone());
                                            }
                                        }
                                        ImageSource::from(uri.clone())
                                    }),
                            ),
                    )
                    .into_any_element()
            }
        };

        let menu_item = |id: &'static str,
                         icon: IconName,
                         label: &'static str,
                         shortcut: &'static str,
                         active: bool,
                         danger: bool| {
            div()
                .id(id)
                .w_full()
                .px_2p5()
                .py_1p5()
                .rounded(theme.radius)
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_between()
                .text_xs()
                .when(danger, |d| {
                    d.text_color(theme.danger)
                        .hover(|s| s.bg(theme.danger).text_color(theme.danger_foreground))
                })
                .when(!danger && active, |d| {
                    d.text_color(theme.primary)
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .hover(|s| s.bg(theme.muted))
                })
                .when(!danger && !active, |d| {
                    d.text_color(theme.foreground)
                        .hover(|s| s.bg(theme.muted))
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(Icon::new(icon).size(px(13.)))
                        .child(label),
                )
                .when(!shortcut.is_empty(), |d| {
                    d.child(
                        div()
                            .text_color(theme.muted_foreground)
                            .font_family(theme.mono_font_family.clone())
                            .child(shortcut),
                    )
                })
        };

        let active_tags = parse_tags_csv(&self.tags_input.read(cx).value());

        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .relative()
            .bg(theme.background)
            .flex()
            .flex_col()
            .overflow_hidden()
            // Minimal single-row title bar: title + subtle status + single "..." menu button
            .child(
                div()
                    .px_4()
                    .py_2()
                    .border_b_1()
                    .border_color(theme.border)
                    .flex()
                    .items_center()
                    .gap_2()
                    .when(self.draft_color != NoteColor::White, |d| {
                        d.child(
                            div()
                                .size(px(9.))
                                .rounded(px(999.))
                                .bg(self.draft_color.swatch())
                                .flex_shrink_0(),
                        )
                    })
                    .when(self.draft_pinned, |d| {
                        d.child(
                            Icon::new(IconName::Pin)
                                .size(px(13.))
                                .text_color(theme.primary),
                        )
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_base()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(Input::new(&self.title_input).appearance(false)),
                    )
                    .when(!active_tags.is_empty(), |d| {
                        d.child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .flex_shrink_0()
                                .children(active_tags.iter().take(3).map(|t| {
                                    div()
                                        .px_1p5()
                                        .py_0p5()
                                        .rounded(theme.radius)
                                        .bg(theme.muted)
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child(format!("#{t}"))
                                })),
                        )
                    })
                    .when_some(save_badge, |d, (label, is_err)| {
                        d.child(
                            div()
                                .text_xs()
                                .text_color(if is_err {
                                    theme.danger
                                } else {
                                    theme.muted_foreground
                                })
                                .flex_shrink_0()
                                .child(label),
                        )
                    })
                    .child(
                        Button::new("btn-note-menu")
                            .xsmall()
                            .icon(IconName::Ellipsis)
                            .when(self.show_note_menu, |b| b.primary())
                            .when(!self.show_note_menu, |b| b.ghost())
                            .tooltip("Note Actions")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_note_menu = !this.show_note_menu;
                                this.confirm_delete_id = None;
                                cx.notify();
                            })),
                    ),
            )
            // Main editor / preview area
            .child(editor_surface)
            // Embedded media thumbnails strip (click thumbnail for lightbox)
            .when(!media_ids.is_empty(), |el| {
                let active_note_id = self.selected_note_id.clone().unwrap_or_default();
                el.child(
                    div()
                        .h(px(88.))
                        .px_4()
                        .py_2()
                        .border_t_1()
                        .border_color(theme.border)
                        .bg(theme.sidebar)
                        .flex()
                        .items_center()
                        .gap_2()
                        .overflow_x_scrollbar()
                        .children(media_ids.into_iter().enumerate().map(|(i, mid)| {
                            let key = format!("{active_note_id}:{mid}");
                            if let Some(path) = media_map_snapshot.get(&key) {
                                let click_path = path.clone();
                                div()
                                    .id(ElementId::Name(format!("media-thumb-{i}").into()))
                                    .h(px(68.))
                                    .w(px(92.))
                                    .rounded(theme.radius)
                                    .border_1()
                                    .border_color(theme.border)
                                    .overflow_hidden()
                                    .flex_shrink_0()
                                    .cursor_pointer()
                                    .hover(|s| s.border_color(theme.primary))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.lightbox_image = Some(click_path.clone());
                                        cx.notify();
                                    }))
                                    .child(img(path.clone()).size_full())
                                    .into_any_element()
                            } else {
                                div()
                                    .h(px(68.))
                                    .w(px(92.))
                                    .rounded(theme.radius)
                                    .border_1()
                                    .border_color(theme.border)
                                    .bg(theme.muted)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .flex_shrink_0()
                                    .child("Loading…")
                                    .into_any_element()
                            }
                        })),
                )
            })
            // Floating "..." Note Actions popover menu
            .when(self.show_note_menu, |el| {
                let del_note_id = note_id.clone();
                el.child(
                    div()
                        .id("note-menu-backdrop")
                        .absolute()
                        .inset_0()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.show_note_menu = false;
                            this.confirm_delete_id = None;
                            cx.notify();
                        })),
                )
                .child(
                    div()
                        .id("note-menu-popover")
                        .absolute()
                        .top(px(44.))
                        .right(px(12.))
                        .w(px(248.))
                        .p_2p5()
                        .rounded(theme.radius_lg)
                        .bg(theme.popover)
                        .border_1()
                        .border_color(theme.border)
                        .flex()
                        .flex_col()
                        .gap_1()
                        // Color swatches inside menu
                        .child(
                            div()
                                .px_1()
                                .py_1()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child("Color"),
                                )
                                .child(div().flex().items_center().gap_1p5().children(
                                    NoteColor::ALL.into_iter().map(|c| {
                                        let active = self.draft_color == c;
                                        div()
                                            .id(ElementId::Name(
                                                format!("menu-color-{}", c.api_value()).into(),
                                            ))
                                            .size(px(18.))
                                            .rounded(px(999.))
                                            .bg(c.swatch())
                                            .border_2()
                                            .border_color(if active {
                                                theme.primary
                                            } else {
                                                theme.border
                                            })
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.draft_color = c;
                                                this.save_current_note(cx);
                                            }))
                                    }),
                                )),
                        )
                        // Tags input inside menu
                        .child(
                            div()
                                .px_1()
                                .pb_1()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child("Tags"),
                                )
                                .child(Input::new(&self.tags_input).xsmall()),
                        )
                        .child(div().h(px(1.)).w_full().bg(theme.border).my_0p5())
                        .child(
                            menu_item(
                                "menu-pin",
                                IconName::Pin,
                                if self.draft_pinned {
                                    "Unpin Note"
                                } else {
                                    "Pin Note"
                                },
                                "Ctrl+Shift+P",
                                self.draft_pinned,
                                false,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.draft_pinned = !this.draft_pinned;
                                this.show_note_menu = false;
                                this.save_current_note(cx);
                            })),
                        )
                        .child(
                            menu_item(
                                "menu-attach",
                                IconName::Image,
                                if self.uploading_media {
                                    "Uploading Image…"
                                } else {
                                    "Attach Image"
                                },
                                "",
                                false,
                                false,
                            )
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.show_note_menu = false;
                                this.attach_image_via_portal(window, cx);
                            })),
                        )
                        .child(
                            menu_item(
                                "menu-ai",
                                IconName::Sparkles,
                                if self.analyzing {
                                    "Analyzing…"
                                } else {
                                    "AI OCR & Summary"
                                },
                                "",
                                false,
                                false,
                            )
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.show_note_menu = false;
                                this.analyze_selected_note(window, cx);
                            })),
                        )
                        .child(
                            menu_item(
                                "menu-share",
                                IconName::Share2,
                                if is_shared {
                                    "Disable Public Share"
                                } else {
                                    "Share Public Link"
                                },
                                "",
                                is_shared,
                                false,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_note_menu = false;
                                this.toggle_share_selected(cx);
                            })),
                        )
                        .child(
                            menu_item("menu-save", IconName::Save, "Save Now", "Ctrl+S", false, false)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.show_note_menu = false;
                                    this.save_current_note(cx);
                                })),
                        )
                        .child(div().h(px(1.)).w_full().bg(theme.border).my_0p5())
                        .child(if confirming_delete {
                            menu_item(
                                "menu-delete-confirm",
                                IconName::Trash,
                                "Click Again to Delete",
                                "",
                                false,
                                true,
                            )
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.show_note_menu = false;
                                this.delete_note_by_id(del_note_id.clone(), window, cx);
                            }))
                        } else {
                            menu_item("menu-delete", IconName::Trash, "Delete Note", "", false, true)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.confirm_delete_id = Some(del_note_id.clone());
                                    cx.notify();
                                }))
                        }),
                )
            })
            .into_any_element()
    }

    fn render_status_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let showing = self.filtered_indices.len();
        let total = self.notes.len();
        let filter_summary = if showing == total {
            format!("{total} notes")
        } else {
            format!("{showing} / {total} notes")
        };

        let body_text = self.body_input.read(cx).value();
        let char_count = body_text.chars().count();
        let line_count = body_text.lines().count().max(1);
        let updated = self
            .selected_note_id
            .as_deref()
            .and_then(|id| self.notes.iter().find(|n| n.id == id))
            .map(|n| n.short_date())
            .unwrap_or_default();

        div()
            .h(px(24.))
            .w_full()
            .px_3()
            .bg(theme.sidebar)
            .border_t_1()
            .border_color(theme.border)
            .flex()
            .items_center()
            .justify_between()
            .text_xs()
            .text_color(theme.muted_foreground)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(filter_summary)
                    .when(self.focus_mode, |el| el.child("Focus Mode")),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .when(self.selected_note_id.is_some(), |el| {
                        el.child(format!("{line_count} ln · {char_count} ch"))
                            .when(!updated.is_empty(), |d| d.child(updated))
                    })
                    .child(
                        div()
                            .id("status-shortcuts")
                            .cursor_pointer()
                            .hover(|s| s.text_color(theme.foreground))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_help = !this.show_help;
                                cx.notify();
                            }))
                            .child("Ctrl+/ Shortcuts"),
                    ),
            )
    }

    fn render_toast(&self, msg: String, is_error: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        div()
            .id("floating-toast")
            .absolute()
            .bottom(px(34.))
            .right(px(14.))
            .max_w(px(380.))
            .px_3()
            .py_2()
            .rounded(theme.radius)
            .border_1()
            .border_color(if is_error { theme.danger } else { theme.primary })
            .bg(if is_error { theme.danger } else { theme.popover })
            .text_color(if is_error {
                theme.danger_foreground
            } else {
                theme.foreground
            })
            .text_xs()
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| {
                this.clear_toast(cx);
            }))
            .flex()
            .items_center()
            .gap_2()
            .child(div().truncate().child(msg))
            .child(Icon::new(IconName::X).size(px(12.)))
    }

    fn render_lightbox(&self, path: PathBuf, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        div()
            .id("media-lightbox")
            .absolute()
            .inset_0()
            .bg(gpui::hsla(0., 0., 0., 0.78))
            .p_8()
            .flex()
            .items_center()
            .justify_center()
            .on_click(cx.listener(|this, _, _, cx| {
                this.lightbox_image = None;
                cx.notify();
            }))
            .child(
                div()
                    .max_w_full()
                    .max_h_full()
                    .rounded(theme.radius_lg)
                    .border_1()
                    .border_color(theme.border)
                    .overflow_hidden()
                    .bg(theme.popover)
                    .child(img(path).max_w(px(1100.)).max_h(px(760.))),
            )
    }

    fn render_help_overlay(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let shortcuts = [
            ("Ctrl + N", "New note"),
            ("Ctrl + S", "Save note immediately"),
            ("Ctrl + K / Ctrl + F", "Search notes"),
            ("Ctrl + P", "Toggle Edit / Preview"),
            ("Ctrl + \\", "Toggle Focus Mode"),
            ("Ctrl + B", "Toggle left sidebar"),
            ("Ctrl + R", "Sync with ZeNotes server"),
            ("Ctrl + Shift + P", "Pin / unpin current note"),
            ("Alt + Up / Down", "Previous / next note"),
            ("Ctrl + / or F1", "Toggle this shortcuts overlay"),
            ("Esc", "Close overlay / clear search"),
            ("Ctrl + Q", "Quit ZeNotes"),
        ];

        div()
            .id("help-backdrop")
            .absolute()
            .inset_0()
            .bg(gpui::hsla(0., 0., 0., 0.45))
            .flex()
            .items_center()
            .justify_center()
            .on_click(cx.listener(|this, _, _, cx| {
                this.show_help = false;
                cx.notify();
            }))
            .child(
                div()
                    .w(px(420.))
                    .p_5()
                    .rounded(theme.radius_lg)
                    .bg(theme.popover)
                    .border_1()
                    .border_color(theme.border)
                    .flex()
                    .flex_col()
                    .gap_2p5()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .pb_1()
                            .child(
                                div()
                                    .text_base()
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .child("Keyboard Shortcuts"),
                            )
                            .child(
                                Button::new("close-help")
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::X)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.show_help = false;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .children(shortcuts.into_iter().map(|(keys, desc)| {
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .text_xs()
                            .py_0p5()
                            .child(div().text_color(theme.muted_foreground).child(desc))
                            .child(
                                div()
                                    .px_2()
                                    .py_0p5()
                                    .rounded(theme.radius)
                                    .bg(theme.muted)
                                    .font_family(theme.mono_font_family.clone())
                                    .child(keys),
                            )
                    })),
            )
    }
}

impl Render for ZeNotesApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();

        div()
            .key_context("ZeNotes")
            .track_focus(&self.focus_handle)
            .size_full()
            .relative()
            .bg(theme.background)
            .text_color(theme.foreground)
            .on_action(cx.listener(|this, _: &NewNote, window, cx| {
                this.create_new_note(window, cx);
            }))
            .on_action(cx.listener(|this, _: &SaveNote, _, cx| {
                this.save_current_note(cx);
            }))
            .on_action(cx.listener(|this, _: &FocusSearch, window, cx| {
                this.focus_mode = false;
                this.search_input.update(cx, |i, cx| i.focus(window, cx));
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &CycleEditorMode, _, cx| {
                this.editor_mode = this.editor_mode.toggle();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &SyncNotes, window, cx| {
                this.start_progressive_sync(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleSidebar, _, cx| {
                if this.focus_mode {
                    this.focus_mode = false;
                    this.sidebar_open = true;
                } else {
                    this.sidebar_open = !this.sidebar_open;
                }
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleFocusMode, _, cx| {
                this.focus_mode = !this.focus_mode;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &TogglePin, _, cx| {
                if this.selected_note_id.is_some() {
                    this.draft_pinned = !this.draft_pinned;
                    this.save_current_note(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ToggleHelp, _, cx| {
                this.show_help = !this.show_help;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &DismissOverlay, _, cx| {
                if this.lightbox_image.is_some() {
                    this.lightbox_image = None;
                    cx.notify();
                } else if this.show_note_menu {
                    this.show_note_menu = false;
                    this.confirm_delete_id = None;
                    cx.notify();
                } else if this.show_help {
                    this.show_help = false;
                    cx.notify();
                } else if this.confirm_delete_id.is_some() {
                    this.confirm_delete_id = None;
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &SelectPrevNote, window, cx| {
                this.select_adjacent_note(-1, window, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectNextNote, window, cx| {
                this.select_adjacent_note(1, window, cx);
            }))
            .on_action(cx.listener(|this, _: &QuitApp, _, cx| {
                if matches!(this.save_state, SaveState::Dirty) {
                    this.save_current_note(cx);
                }
                cx.quit();
            }))
            .child(if self.session.user.is_none() {
                self.render_auth_screen(cx)
            } else {
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .child(self.render_top_bar(cx))
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .flex()
                            .flex_row()
                            .overflow_hidden()
                            .when(self.sidebar_open && !self.focus_mode, |el| {
                                el.child(self.render_sidebar(cx))
                            })
                            .when(!self.focus_mode, |el| el.child(self.render_note_list(cx)))
                            .child(self.render_editor_pane(cx)),
                    )
                    .child(self.render_status_bar(cx))
                    .into_any_element()
            })
            .when_some(self.toast.clone(), |el, (msg, is_error)| {
                el.child(self.render_toast(msg, is_error, cx))
            })
            .when_some(self.lightbox_image.clone(), |el, path| {
                el.child(self.render_lightbox(path, cx))
            })
            .when(self.show_help, |el| el.child(self.render_help_overlay(cx)))
    }
}

fn guess_image_mime(path: &PathBuf) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("gif") => "image/gif",
        Some("bmp") => "image/bmp",
        Some("avif") => "image/avif",
        Some("heic") | Some("heif") => "image/heic",
        _ => "application/octet-stream",
    }
}
