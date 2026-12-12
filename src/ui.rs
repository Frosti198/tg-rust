use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::process::Command;

use chrono::{DateTime, Local};
use eframe::egui::{self, Color32, CornerRadius, Margin, RichText, Sense, Stroke, Vec2};
use grammers_session::types::{PeerId, PeerRef};
use tokio::sync::mpsc;

use crate::icons;
use crate::tg::{
    ChatKind, ChatMessage, DialogItem, MediaKind, PeerProfileInfo, ReactionItem, TgCmd, TgEvent,
};
use crate::theme::{
    M3Scheme, SeedTheme, WallpaperSeed, bold_font, draw_ambient_glow, emphasized_ease,
    extract_wallpaper_seed, floating_shadow, lerp_color, load_system_fonts, state_layer,
};

const MAX_CACHED_MESSAGES: usize = 1000;
const MAX_MEDIA_TEXTURES: usize = 64;
const MAX_AVATAR_TEXTURES: usize = 128;

#[derive(Debug, Clone, PartialEq, Eq)]
enum AuthScreen {
    Connecting,
    Phone,
    Code,
    Password { hint: String },
    Ready,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ComposeMode {
    New,
    Reply { msg_id: i32, preview: String },
    Edit { msg_id: i32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ChatFilter {
    All,
    Unread,
    Groups,
    Channels,
}

pub struct TgGuiApp {
    cmd_tx: mpsc::UnboundedSender<TgCmd>,
    evt_rx: mpsc::UnboundedReceiver<TgEvent>,

    seed: SeedTheme,
    wallpaper_seed: Option<WallpaperSeed>,
    dark_mode: bool,
    theme_dirty: bool,
    show_theme_sheet: bool,
    is_demo: bool,

    auth_screen: AuthScreen,
    auth_input: String,
    auth_error: Option<String>,

    me_name: String,
    dialogs: Vec<DialogItem>,
    search: String,
    filter: ChatFilter,
    focus_search: bool,

    active_peer: Option<PeerId>,
    messages: HashMap<PeerId, Vec<ChatMessage>>,
    loading_chat: HashSet<PeerId>,
    loading_older: HashSet<PeerId>,
    reached_top: HashSet<PeerId>,
    scrolled_up: bool,
    hovered_msg_id: Option<i32>,
    hover_bar_rect: Option<egui::Rect>,

    // Right Profile / Chat Info drawer
    show_info: bool,
    peer_info: HashMap<PeerId, PeerProfileInfo>,

    // In-chat message search
    show_chat_search: bool,
    chat_search_query: String,
    chat_search_results: Option<Vec<ChatMessage>>,

    // Forward modal
    forward_modal: Option<(PeerRef, i32)>,

    // File picker channel (non-blocking native dialog)
    file_pick_tx: std::sync::mpsc::Sender<PathBuf>,
    file_pick_rx: std::sync::mpsc::Receiver<PathBuf>,

    compose_mode: ComposeMode,
    input_text: String,
    status: String,
    scroll_to_bottom: bool,

    // Bounded GPU texture caches
    media_textures: HashMap<i32, egui::TextureHandle>,
    media_order: VecDeque<i32>,
    requested_media: HashSet<i32>,

    avatar_textures: HashMap<PeerId, egui::TextureHandle>,
    avatar_order: VecDeque<PeerId>,
    requested_avatars: HashSet<PeerId>,

    lightbox_msg_id: Option<i32>,
}

impl TgGuiApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        cmd_tx: mpsc::UnboundedSender<TgCmd>,
        evt_rx: mpsc::UnboundedReceiver<TgEvent>,
        is_demo: bool,
    ) -> Self {
        load_system_fonts(&cc.egui_ctx);
        let wallpaper_seed = extract_wallpaper_seed();
        let seed = if wallpaper_seed.is_some() {
            SeedTheme::Dynamic
        } else {
            SeedTheme::Violet
        };
        let dark_mode = true;
        let dyn_rgb = wallpaper_seed.as_ref().map(|w| w.rgb);
        M3Scheme::from_seed(seed, dark_mode, dyn_rgb).apply_to_egui(&cc.egui_ctx);
        let (file_pick_tx, file_pick_rx) = std::sync::mpsc::channel();

        Self {
            cmd_tx,
            evt_rx,
            seed,
            wallpaper_seed,
            dark_mode,
            theme_dirty: false,
            show_theme_sheet: false,
            is_demo,
            auth_screen: AuthScreen::Connecting,
            auth_input: String::new(),
            auth_error: None,
            me_name: "You".to_string(),
            dialogs: Vec::new(),
            search: String::new(),
            filter: ChatFilter::All,
            focus_search: false,
            active_peer: None,
            messages: HashMap::new(),
            loading_chat: HashSet::new(),
            loading_older: HashSet::new(),
            reached_top: HashSet::new(),
            scrolled_up: false,
            hovered_msg_id: None,
            hover_bar_rect: None,
            show_info: false,
            peer_info: HashMap::new(),
            show_chat_search: false,
            chat_search_query: String::new(),
            chat_search_results: None,
            forward_modal: None,
            file_pick_tx,
            file_pick_rx,
            compose_mode: ComposeMode::New,
            input_text: String::new(),
            status: "Connecting to Telegram...".to_string(),
            scroll_to_bottom: false,
            media_textures: HashMap::new(),
            media_order: VecDeque::new(),
            requested_media: HashSet::new(),
            avatar_textures: HashMap::new(),
            avatar_order: VecDeque::new(),
            requested_avatars: HashSet::new(),
            lightbox_msg_id: None,
        }
    }

    fn drain_events(&mut self, ctx: &egui::Context) {
        // Check native file picker results
        while let Ok(path) = self.file_pick_rx.try_recv() {
            if let Some(ap) = self.active_peer
                && let Some(d) = self.dialogs.iter().find(|d| d.peer_id == ap)
            {
                let caption = std::mem::take(&mut self.input_text).trim().to_string();
                let _ = self.cmd_tx.send(TgCmd::SendFile {
                    peer_ref: d.peer_ref,
                    peer_id: d.peer_id,
                    path,
                    caption,
                });
            }
        }

        while let Ok(evt) = self.evt_rx.try_recv() {
            match evt {
                TgEvent::NeedPhone => {
                    self.auth_screen = AuthScreen::Phone;
                    self.auth_input.clear();
                    self.auth_error = None;
                }
                TgEvent::NeedCode => {
                    self.auth_screen = AuthScreen::Code;
                    self.auth_input.clear();
                    self.auth_error = None;
                }
                TgEvent::NeedPassword { hint } => {
                    self.auth_screen = AuthScreen::Password { hint };
                    self.auth_input.clear();
                    self.auth_error = None;
                }
                TgEvent::AuthError(e) => self.auth_error = Some(e),
                TgEvent::Connected { me_name } => {
                    self.me_name = me_name;
                    self.auth_screen = AuthScreen::Ready;
                    self.status = "Connected".to_string();
                }
                TgEvent::DialogsLoaded(d) => {
                    self.status = format!("{} · {} chats", self.me_name, d.len());
                    if self.is_demo && self.active_peer.is_none()
                        && let Some(first) = d.first()
                    {
                        self.active_peer = Some(first.peer_id);
                        let _ = self.cmd_tx.send(TgCmd::LoadPeerInfo {
                            peer_ref: first.peer_ref,
                            peer_id: first.peer_id,
                        });
                    }
                    self.dialogs = d;
                }
                TgEvent::PeerInfoLoaded(info) => {
                    self.peer_info.insert(info.peer_id, info);
                }
                TgEvent::AvatarLoaded {
                    peer_id,
                    width,
                    height,
                    rgba,
                } => {
                    let img = egui::ColorImage::from_rgba_unmultiplied([width, height], &rgba);
                    let handle = ctx.load_texture(
                        format!("avatar_{}", peer_id.bare_id().unwrap_or(0)),
                        img,
                        egui::TextureOptions::LINEAR,
                    );
                    self.avatar_textures.insert(peer_id, handle);
                    self.avatar_order.push_back(peer_id);
                    while self.avatar_order.len() > MAX_AVATAR_TEXTURES {
                        if let Some(old) = self.avatar_order.pop_front() {
                            self.avatar_textures.remove(&old);
                            self.requested_avatars.remove(&old);
                        }
                    }
                }
                TgEvent::HistoryLoaded {
                    peer_id,
                    messages,
                    prepend,
                    reached_top,
                } => {
                    self.loading_chat.remove(&peer_id);
                    self.loading_older.remove(&peer_id);
                    if reached_top {
                        self.reached_top.insert(peer_id);
                    }
                    let entry = self.messages.entry(peer_id).or_default();
                    if prepend {
                        let added = messages.len();
                        let mut combined = messages;
                        combined.extend(entry.drain(..));
                        let mut seen = HashSet::with_capacity(combined.len());
                        combined.retain(|m| seen.insert(m.id));
                        if combined.len() > MAX_CACHED_MESSAGES {
                            combined.drain(..combined.len() - MAX_CACHED_MESSAGES);
                        }
                        *entry = combined;
                        self.status = format!("Loaded {added} older messages");
                    } else {
                        // Merge with existing cache cleanly so switching back never flickers
                        if entry.is_empty() {
                            *entry = messages;
                            self.scroll_to_bottom = true;
                        } else {
                            let mut combined = std::mem::take(entry);
                            combined.extend(messages);
                            combined.sort_by_key(|m| m.id);
                            combined.dedup_by_key(|m| m.id);
                            if combined.len() > MAX_CACHED_MESSAGES {
                                combined.drain(..combined.len() - MAX_CACHED_MESSAGES);
                            }
                            *entry = combined;
                            if !self.scrolled_up {
                                self.scroll_to_bottom = true;
                            }
                        }
                        if let Some(d) = self.dialogs.iter_mut().find(|d| d.peer_id == peer_id) {
                            d.unread = 0;
                        }
                    }
                }
                TgEvent::SearchResults { peer_id, messages } => {
                    if self.active_peer == Some(peer_id) {
                        self.status = format!("Found {} messages", messages.len());
                        self.chat_search_results = Some(messages);
                    }
                }
                TgEvent::IncomingMessage(msg) => {
                    let peer_id = msg.peer_id;
                    let preview = if !msg.text.is_empty() {
                        msg.text.replace('\n', " ")
                    } else {
                        msg.media_label.clone().unwrap_or_default()
                    };
                    let time_str = msg.time_str.clone();
                    let ts = msg.timestamp;
                    let outgoing = msg.outgoing;

                    let entry = self.messages.entry(peer_id).or_default();
                    if !entry.iter().any(|m| m.id == msg.id) {
                        entry.push(msg);
                        if entry.len() > MAX_CACHED_MESSAGES {
                            entry.remove(0);
                        }
                    }
                    if self.active_peer == Some(peer_id) {
                        self.scroll_to_bottom = true;
                    }

                    if let Some(pos) = self.dialogs.iter().position(|d| d.peer_id == peer_id) {
                        let mut d = self.dialogs.remove(pos);
                        d.preview = preview;
                        d.time_str = time_str;
                        d.last_ts = ts;
                        if !outgoing && self.active_peer != Some(peer_id) {
                            d.unread += 1;
                        }
                        let insert_at = if d.pinned {
                            0
                        } else {
                            self.dialogs
                                .iter()
                                .position(|x| !x.pinned)
                                .unwrap_or(self.dialogs.len())
                        };
                        self.dialogs.insert(insert_at, d);
                    }
                }
                TgEvent::EditedMessage(edited) => {
                    if let Some(list) = self.messages.get_mut(&edited.peer_id)
                        && let Some(m) = list.iter_mut().find(|m| m.id == edited.id)
                    {
                        m.text = edited.text;
                        m.edited = true;
                    }
                }
                TgEvent::DeletedMessages { peer_id, ids } => {
                    if let Some(pid) = peer_id {
                        if let Some(list) = self.messages.get_mut(&pid) {
                            list.retain(|m| !ids.contains(&m.id));
                        }
                    } else {
                        for list in self.messages.values_mut() {
                            list.retain(|m| !ids.contains(&m.id));
                        }
                    }
                }
                TgEvent::ReactionUpdated {
                    peer_id,
                    msg_id,
                    emoji,
                    removed,
                } => {
                    if let Some(list) = self.messages.get_mut(&peer_id)
                        && let Some(m) = list.iter_mut().find(|m| m.id == msg_id)
                    {
                        if removed {
                            for r in &mut m.reactions {
                                if r.chosen {
                                    r.chosen = false;
                                    r.count = (r.count - 1).max(0);
                                }
                            }
                            m.reactions.retain(|r| r.count > 0);
                        } else {
                            for r in &mut m.reactions {
                                if r.chosen && r.emoji != emoji {
                                    r.chosen = false;
                                    r.count = (r.count - 1).max(0);
                                }
                            }
                            if let Some(existing) = m.reactions.iter_mut().find(|r| r.emoji == emoji) {
                                if !existing.chosen {
                                    existing.count += 1;
                                    existing.chosen = true;
                                }
                            } else {
                                m.reactions.push(ReactionItem {
                                    emoji,
                                    count: 1,
                                    chosen: true,
                                });
                            }
                            m.reactions.retain(|r| r.count > 0);
                        }
                    }
                }
                TgEvent::MediaPreviewLoaded {
                    msg_id,
                    width,
                    height,
                    rgba,
                } => {
                    let img = egui::ColorImage::from_rgba_unmultiplied([width, height], &rgba);
                    let handle = ctx.load_texture(
                        format!("media_{msg_id}"),
                        img,
                        egui::TextureOptions::LINEAR,
                    );
                    self.media_textures.insert(msg_id, handle);
                    self.media_order.push_back(msg_id);
                    while self.media_order.len() > MAX_MEDIA_TEXTURES {
                        if let Some(old_id) = self.media_order.pop_front() {
                            self.media_textures.remove(&old_id);
                            self.requested_media.remove(&old_id);
                        }
                    }
                }
                TgEvent::Status(s) => self.status = s,
                TgEvent::Error(e) => self.status = format!("Error: {e}"),
            }
        }
    }

    fn request_avatar_if_needed(&mut self, peer_ref: Option<PeerRef>, peer_id: PeerId) {
        if !self.avatar_textures.contains_key(&peer_id) && self.requested_avatars.insert(peer_id) {
            let _ = self.cmd_tx.send(TgCmd::LoadAvatar { peer_ref, peer_id });
        }
    }

    fn spawn_file_picker(&self, ctx: egui::Context) {
        let tx = self.file_pick_tx.clone();
        std::thread::spawn(move || {
            let out = Command::new("zenity")
                .args(["--file-selection", "--title=Select photo or file to send"])
                .output()
                .or_else(|_| {
                    Command::new("kdialog")
                        .args(["--getopenfilename", "."])
                        .output()
                });
            if let Ok(o) = out
                && o.status.success()
            {
                let p = String::from_utf8_lossy(&o.stdout).trim().to_string();
                if !p.is_empty() {
                    let _ = tx.send(PathBuf::from(p));
                    ctx.request_repaint();
                }
            }
        });
    }

    fn render_auth_screen(&mut self, ui: &mut egui::Ui, scheme: &M3Scheme) {
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(scheme.surface))
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(110.0);
                    egui::Frame::new()
                        .fill(scheme.surface_container)
                        .corner_radius(CornerRadius::same(24))
                        .shadow(floating_shadow(scheme.dark))
                        .inner_margin(Margin::same(32))
                        .show(ui, |ui| {
                            ui.set_max_width(360.0);
                            ui.horizontal(|ui| {
                                icons::draw_avatar(ui, 44.0, "TG", 0, scheme, None);
                                ui.add_space(8.0);
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new("Telegram")
                                            .size(22.0)
                                            .strong()
                                            .color(scheme.on_surface),
                                    );
                                    ui.label(
                                        RichText::new("Material You · Pure Rust")
                                            .size(12.5)
                                            .color(scheme.on_surface_variant),
                                    );
                                });
                            });
                            ui.add_space(20.0);

                            match self.auth_screen.clone() {
                                AuthScreen::Connecting => {
                                    ui.horizontal(|ui| {
                                        ui.spinner();
                                        ui.label(
                                            RichText::new("Connecting to Telegram DC...")
                                                .color(scheme.on_surface_variant),
                                        );
                                    });
                                }
                                AuthScreen::Phone => {
                                    ui.label(
                                        RichText::new("Phone number")
                                            .size(13.0)
                                            .color(scheme.on_surface_variant),
                                    );
                                    ui.add_space(4.0);
                                    let resp = ui.add(
                                        egui::TextEdit::singleline(&mut self.auth_input)
                                            .hint_text("+7 700 123 45 67")
                                            .margin(Margin::symmetric(14, 10))
                                            .desired_width(320.0),
                                    );
                                    ui.add_space(14.0);
                                    let submit = m3_primary_button(ui, "Continue", scheme).clicked()
                                        || (resp.lost_focus()
                                            && ui.input(|i| i.key_pressed(egui::Key::Enter)));
                                    if submit && !self.auth_input.trim().is_empty() {
                                        let _ = self
                                            .cmd_tx
                                            .send(TgCmd::SubmitPhone(self.auth_input.clone()));
                                    }
                                }
                                AuthScreen::Code => {
                                    ui.label(
                                        RichText::new("Verification code from Telegram")
                                            .size(13.0)
                                            .color(scheme.on_surface_variant),
                                    );
                                    ui.add_space(4.0);
                                    let resp = ui.add(
                                        egui::TextEdit::singleline(&mut self.auth_input)
                                            .hint_text("12345")
                                            .margin(Margin::symmetric(14, 10))
                                            .desired_width(320.0),
                                    );
                                    ui.add_space(14.0);
                                    let submit = m3_primary_button(ui, "Sign in", scheme).clicked()
                                        || (resp.lost_focus()
                                            && ui.input(|i| i.key_pressed(egui::Key::Enter)));
                                    if submit && !self.auth_input.trim().is_empty() {
                                        let _ = self
                                            .cmd_tx
                                            .send(TgCmd::SubmitCode(self.auth_input.clone()));
                                    }
                                }
                                AuthScreen::Password { hint } => {
                                    ui.label(
                                        RichText::new(format!("2FA Password (hint: {hint})"))
                                            .size(13.0)
                                            .color(scheme.on_surface_variant),
                                    );
                                    ui.add_space(4.0);
                                    let resp = ui.add(
                                        egui::TextEdit::singleline(&mut self.auth_input)
                                            .password(true)
                                            .margin(Margin::symmetric(14, 10))
                                            .desired_width(320.0),
                                    );
                                    ui.add_space(14.0);
                                    let submit = m3_primary_button(ui, "Unlock", scheme).clicked()
                                        || (resp.lost_focus()
                                            && ui.input(|i| i.key_pressed(egui::Key::Enter)));
                                    if submit && !self.auth_input.is_empty() {
                                        let _ = self
                                            .cmd_tx
                                            .send(TgCmd::SubmitPassword(self.auth_input.clone()));
                                    }
                                }
                                AuthScreen::Ready => {}
                            }

                            if let Some(ref err) = self.auth_error {
                                ui.add_space(12.0);
                                ui.label(RichText::new(err).size(13.0).color(scheme.error));
                            }
                        });
                });
            });
    }

    fn send_current_input(&mut self) {
        let text = self.input_text.trim().to_string();
        if text.is_empty() {
            return;
        }
        let Some(active_peer) = self.active_peer else { return; };
        let Some(dialog) = self.dialogs.iter().find(|d| d.peer_id == active_peer) else { return; };
        let peer_ref = dialog.peer_ref;
        let peer_id = dialog.peer_id;
        self.input_text.clear();

        match std::mem::replace(&mut self.compose_mode, ComposeMode::New) {
            ComposeMode::New => {
                let _ = self.cmd_tx.send(TgCmd::SendMessage {
                    peer_ref,
                    peer_id,
                    text,
                    reply_to: None,
                });
            }
            ComposeMode::Reply { msg_id, .. } => {
                let _ = self.cmd_tx.send(TgCmd::SendMessage {
                    peer_ref,
                    peer_id,
                    text,
                    reply_to: Some(msg_id),
                });
            }
            ComposeMode::Edit { msg_id } => {
                let _ = self.cmd_tx.send(TgCmd::EditMessage {
                    peer_ref,
                    peer_id,
                    msg_id,
                    text,
                });
            }
        }
    }

    fn render_info_drawer(&mut self, ui: &mut egui::Ui, scheme: &M3Scheme, dialog: &DialogItem) {
        if !self.show_info {
            return;
        }
        let peer_id = dialog.peer_id;
        let info = self.peer_info.get(&peer_id).cloned();
        let seed = peer_id.bare_id().unwrap_or(0) as u64;
        let avatar = self.avatar_textures.get(&peer_id).cloned();
        let photo_ids: Vec<i32> = self
            .messages
            .get(&peer_id)
            .map(|list| {
                list.iter()
                    .rev()
                    .filter(|m| m.media_kind == MediaKind::Photo && self.media_textures.contains_key(&m.id))
                    .map(|m| m.id)
                    .take(9)
                    .collect()
            })
            .unwrap_or_default();

        let mut close_drawer = false;
        let mut open_lb = None;

        egui::Panel::right("info_drawer")
            .default_size(290.0)
            .min_size(250.0)
            .max_size(340.0)
            .frame(
                egui::Frame::new()
                    .fill(scheme.surface)
                    .inner_margin(Margin {
                        left: 6,
                        right: 12,
                        top: 12,
                        bottom: 12,
                    }),
            )
            .show(ui, |ui| {
                egui::Frame::new()
                    .fill(scheme.surface_container_low)
                    .corner_radius(CornerRadius::same(22))
                    .shadow(floating_shadow(scheme.dark))
                    .inner_margin(Margin::same(16))
                    .show(ui, |ui| {
                        ui.set_min_height(ui.available_height());
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Chat Info")
                                    .size(16.0)
                                    .strong()
                                    .color(scheme.on_surface),
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if icons::icon_button(
                                    ui,
                                    28.0,
                                    14,
                                    "Close",
                                    Color32::TRANSPARENT,
                                    scheme.surface_container_high,
                                    scheme.on_surface_variant,
                                    icons::draw_close,
                                )
                                .clicked()
                                {
                                    close_drawer = true;
                                }
                            });
                        });
                        ui.add_space(16.0);

                        egui::ScrollArea::vertical()
                            .id_salt("info_scroll")
                            .show(ui, |ui| {
                                ui.vertical_centered(|ui| {
                                    let online = info
                                        .as_ref()
                                        .map(|i| i.is_online)
                                        .unwrap_or(dialog.is_online);
                                    icons::draw_avatar_with_status(
                                        ui,
                                        84.0,
                                        &dialog.title,
                                        seed,
                                        scheme,
                                        avatar.as_ref(),
                                        online,
                                        scheme.surface_container_low,
                                    );
                                    ui.add_space(10.0);
                                    ui.label(
                                        RichText::new(&dialog.title)
                                            .font(bold_font(17.5))
                                            .color(scheme.on_surface),
                                    );
                                    let (status_str, is_online) = info
                                        .as_ref()
                                        .map(|i| (i.status_text.as_str(), i.is_online))
                                        .unwrap_or((dialog.status_text.as_str(), dialog.is_online));
                                    ui.label(
                                        RichText::new(status_str).size(12.5).color(if is_online {
                                            scheme.online
                                        } else {
                                            scheme.on_surface_variant
                                        }),
                                    );
                                });

                                ui.add_space(16.0);

                                // Metadata card
                                egui::Frame::new()
                                    .fill(scheme.surface_container)
                                    .corner_radius(CornerRadius::same(16))
                                    .inner_margin(Margin::same(12))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        if let Some(ref uname) = info
                                            .as_ref()
                                            .and_then(|i| i.username.clone())
                                            .or_else(|| dialog.username.clone())
                                        {
                                            ui.label(
                                                RichText::new("Username")
                                                    .size(11.0)
                                                    .color(scheme.on_surface_variant),
                                            );
                                            if ui
                                                .add(
                                                    egui::Label::new(
                                                        RichText::new(format!("@{uname}"))
                                                            .size(13.5)
                                                            .color(scheme.primary),
                                                    )
                                                    .sense(Sense::click()),
                                                )
                                                .on_hover_text("Click to copy")
                                                .clicked()
                                            {
                                                ui.ctx().copy_text(format!("@{uname}"));
                                                self.status = format!("Copied @{uname}");
                                            }
                                            ui.add_space(8.0);
                                        }

                                        if let Some(ref phone) = info.as_ref().and_then(|i| i.phone.clone()) {
                                            ui.label(
                                                RichText::new("Phone")
                                                    .size(11.0)
                                                    .color(scheme.on_surface_variant),
                                            );
                                            ui.label(
                                                RichText::new(phone)
                                                    .size(13.5)
                                                    .color(scheme.on_surface),
                                            );
                                            ui.add_space(8.0);
                                        }

                                        if let Some(cnt) = info.as_ref().and_then(|i| i.members_count) {
                                            ui.label(
                                                RichText::new("Members")
                                                    .size(11.0)
                                                    .color(scheme.on_surface_variant),
                                            );
                                            ui.label(
                                                RichText::new(cnt.to_string())
                                                    .size(13.5)
                                                    .color(scheme.on_surface),
                                            );
                                            ui.add_space(8.0);
                                        }

                                        if let Some(ref bio) = info.as_ref().and_then(|i| i.bio.clone()) {
                                            ui.label(
                                                RichText::new("Bio / About")
                                                    .size(11.0)
                                                    .color(scheme.on_surface_variant),
                                            );
                                            ui.label(
                                                RichText::new(bio)
                                                    .size(13.0)
                                                    .color(scheme.on_surface),
                                            );
                                        } else if info.is_none() {
                                            ui.horizontal(|ui| {
                                                ui.spinner();
                                                ui.label(
                                                    RichText::new("Loading profile...")
                                                        .size(12.5)
                                                        .color(scheme.on_surface_variant),
                                                );
                                            });
                                        }
                                    });

                                if !photo_ids.is_empty() {
                                    ui.add_space(14.0);
                                    ui.label(
                                        RichText::new(format!("Shared Photos ({})", photo_ids.len()))
                                            .size(12.5)
                                            .strong()
                                            .color(scheme.on_surface_variant),
                                    );
                                    ui.add_space(6.0);
                                    ui.horizontal_wrapped(|ui| {
                                        for pid in &photo_ids {
                                            if let Some(tex) = self.media_textures.get(pid) {
                                                let resp = ui
                                                    .add(
                                                        egui::Image::new((
                                                            tex.id(),
                                                            Vec2::splat(74.0),
                                                        ))
                                                        .corner_radius(CornerRadius::same(10))
                                                        .sense(Sense::click()),
                                                    )
                                                    .on_hover_text("Open photo");
                                                if resp.clicked() {
                                                    open_lb = Some(*pid);
                                                }
                                            }
                                        }
                                    });
                                }
                            });
                    });
            });

        if close_drawer {
            self.show_info = false;
        }
        if let Some(id) = open_lb {
            self.lightbox_msg_id = Some(id);
        }
    }

    fn render_forward_modal(&mut self, ctx: &egui::Context, scheme: &M3Scheme) {
        let Some((from_peer, msg_id)) = self.forward_modal else { return; };
        let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let mut target: Option<(PeerRef, String)> = None;

        egui::Area::new(egui::Id::unique("forward_modal"))
            .order(egui::Order::Foreground)
            .fixed_pos(egui::Pos2::ZERO)
            .show(ctx, |ui| {
                let screen = ctx.content_rect();
                if ui.allocate_rect(screen, Sense::click()).clicked() {
                    close = true;
                }
                ui.painter()
                    .rect_filled(screen, CornerRadius::ZERO, Color32::from_black_alpha(160));

                let rect = egui::Rect::from_center_size(screen.center(), Vec2::new(360.0, 440.0));
                ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                    egui::Frame::new()
                        .fill(scheme.surface_container)
                        .corner_radius(CornerRadius::same(24))
                        .shadow(floating_shadow(scheme.dark))
                        .inner_margin(Margin::same(18))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("Forward to...")
                                        .size(16.0)
                                        .strong()
                                        .color(scheme.on_surface),
                                );
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if icons::icon_button(
                                        ui,
                                        28.0,
                                        14,
                                        "Close",
                                        Color32::TRANSPARENT,
                                        scheme.surface_container_high,
                                        scheme.on_surface,
                                        icons::draw_close,
                                    )
                                    .clicked()
                                    {
                                        close = true;
                                    }
                                });
                            });
                            ui.add_space(10.0);
                            egui::ScrollArea::vertical().show(ui, |ui| {
                                for d in &self.dialogs {
                                    let seed = d.peer_id.bare_id().unwrap_or(0) as u64;
                                    let av = self.avatar_textures.get(&d.peer_id);
                                    let resp = egui::Frame::new()
                                        .fill(scheme.surface_container_high)
                                        .corner_radius(CornerRadius::same(14))
                                        .inner_margin(Margin::symmetric(10, 6))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.horizontal(|ui| {
                                                icons::draw_avatar(ui, 30.0, &d.title, seed, scheme, av);
                                                ui.label(RichText::new(&d.title).color(scheme.on_surface));
                                            });
                                        })
                                        .response
                                        .interact(Sense::click());
                                    if resp.clicked() {
                                        target = Some((d.peer_ref, d.title.clone()));
                                    }
                                    ui.add_space(4.0);
                                }
                            });
                        });
                });
            });

        if let Some((to_peer, title)) = target {
            let _ = self.cmd_tx.send(TgCmd::ForwardMessage {
                from_peer,
                to_peer,
                msg_id,
            });
            self.status = format!("Forwarding to {title}...");
            close = true;
        }
        if close {
            self.forward_modal = None;
        }
    }

    fn render_lightbox(&mut self, ctx: &egui::Context, scheme: &M3Scheme) {
        let Some(msg_id) = self.lightbox_msg_id else { return; };
        let Some(tex) = self.media_textures.get(&msg_id).cloned() else {
            self.lightbox_msg_id = None;
            return;
        };

        let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let mut open_ext = false;

        egui::Area::new(egui::Id::unique("photo_lightbox"))
            .order(egui::Order::Foreground)
            .fixed_pos(egui::Pos2::ZERO)
            .show(ctx, |ui| {
                let screen = ctx.content_rect();
                if ui.allocate_rect(screen, Sense::click()).clicked() {
                    close = true;
                }
                ui.painter()
                    .rect_filled(screen, CornerRadius::ZERO, Color32::from_black_alpha(190));

                let card_w = (screen.width() * 0.82).min(780.0);
                let card_h = (screen.height() * 0.82).min(640.0);
                let card_rect = egui::Rect::from_center_size(screen.center(), Vec2::new(card_w, card_h));

                ui.scope_builder(egui::UiBuilder::new().max_rect(card_rect), |ui| {
                    egui::Frame::new()
                        .fill(scheme.surface_container)
                        .corner_radius(CornerRadius::same(24))
                        .shadow(floating_shadow(scheme.dark))
                        .inner_margin(Margin::same(16))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("Photo #{msg_id}"))
                                        .size(15.0)
                                        .strong()
                                        .color(scheme.on_surface),
                                );
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if icons::icon_button(
                                        ui,
                                        32.0,
                                        16,
                                        "Close (Esc)",
                                        scheme.surface_container_high,
                                        scheme.surface_container_highest,
                                        scheme.on_surface,
                                        icons::draw_close,
                                    )
                                    .clicked()
                                    {
                                        close = true;
                                    }
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("Open externally")
                                                    .color(scheme.on_secondary_container),
                                            )
                                            .fill(scheme.secondary_container)
                                            .corner_radius(CornerRadius::same(16)),
                                        )
                                        .clicked()
                                    {
                                        open_ext = true;
                                    }
                                });
                            });
                            ui.add_space(10.0);
                            let sz = tex.resolution_vec2();
                            let avail = ui.available_size();
                            let scale = (avail.x / sz.x).min(avail.y / sz.y).min(2.5);
                            ui.centered_and_justified(|ui| {
                                ui.add(
                                    egui::Image::new((tex.id(), sz * scale))
                                        .corner_radius(CornerRadius::same(14)),
                                );
                            });
                        });
                });
            });

        if open_ext
            && let Some(active_peer) = self.active_peer
            && let Some(dialog) = self.dialogs.iter().find(|d| d.peer_id == active_peer)
        {
            let _ = self.cmd_tx.send(TgCmd::DownloadAndOpenMedia {
                peer_ref: dialog.peer_ref,
                peer_id: dialog.peer_id,
                msg_id,
                play_audio: false,
            });
        }
        if close {
            self.lightbox_msg_id = None;
        }
    }

    fn render_theme_sheet(&mut self, ctx: &egui::Context, scheme: &M3Scheme) {
        if !self.show_theme_sheet {
            return;
        }
        let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let dyn_rgb = self.wallpaper_seed.as_ref().map(|w| w.rgb);

        egui::Area::new(egui::Id::unique("m3_theme_sheet"))
            .order(egui::Order::Foreground)
            .fixed_pos(egui::Pos2::ZERO)
            .show(ctx, |ui| {
                let screen = ctx.content_rect();
                if ui.allocate_rect(screen, Sense::click()).clicked() {
                    close = true;
                }
                ui.painter()
                    .rect_filled(screen, CornerRadius::ZERO, Color32::from_black_alpha(110));

                let card_pos = egui::Pos2::new(86.0, (screen.bottom() - 370.0).max(24.0));
                let card_rect = egui::Rect::from_min_size(card_pos, Vec2::new(330.0, 344.0));

                ui.scope_builder(egui::UiBuilder::new().max_rect(card_rect), |ui| {
                    egui::Frame::new()
                        .fill(scheme.surface_container_high)
                        .corner_radius(CornerRadius::same(28))
                        .shadow(floating_shadow(scheme.dark))
                        .inner_margin(Margin::same(20))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("Material You")
                                        .font(bold_font(18.0))
                                        .color(scheme.on_surface),
                                );
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if icons::icon_button(
                                        ui,
                                        30.0,
                                        15,
                                        "Close (Esc)",
                                        Color32::TRANSPARENT,
                                        state_layer(scheme.surface_container_high, scheme.on_surface, 0.08),
                                        scheme.on_surface_variant,
                                        icons::draw_close,
                                    )
                                    .clicked()
                                    {
                                        close = true;
                                    }
                                });
                            });

                            let subtitle = if self.seed == SeedTheme::Dynamic {
                                if let Some(ref ws) = self.wallpaper_seed {
                                    format!("Dynamic color · {}", truncate(&ws.name, 26))
                                } else {
                                    "Dynamic color · Default seed".to_string()
                                }
                            } else {
                                format!("Expressive palette · {}", self.seed.label())
                            };
                            ui.label(
                                RichText::new(subtitle)
                                    .size(12.0)
                                    .color(scheme.on_surface_variant),
                            );
                            ui.add_space(14.0);

                            // M3 Expressive Segmented Pill Switch: Dark | Light
                            egui::Frame::new()
                                .fill(scheme.surface_container)
                                .corner_radius(CornerRadius::same(22))
                                .inner_margin(Margin::same(4))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        let half_w = (ui.available_width() - 6.0) * 0.5;
                                        for (is_dark, label) in [(true, "Dark"), (false, "Light")] {
                                            let active = self.dark_mode == is_dark;
                                            let fill = if active {
                                                scheme.secondary_container
                                            } else {
                                                Color32::TRANSPARENT
                                            };
                                            let fg = if active {
                                                scheme.on_secondary_container
                                            } else {
                                                scheme.on_surface_variant
                                            };
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new(label)
                                                            .font(bold_font(13.0))
                                                            .color(fg),
                                                    )
                                                    .fill(fill)
                                                    .corner_radius(CornerRadius::same(18))
                                                    .min_size(Vec2::new(half_w, 34.0)),
                                                )
                                                .clicked()
                                                && self.dark_mode != is_dark
                                            {
                                                self.dark_mode = is_dark;
                                                self.theme_dirty = true;
                                            }
                                        }
                                    });
                                });

                            ui.add_space(16.0);

                            // 3x2 Material You Expressive Swatch Grid
                            for row in SeedTheme::ALL.chunks(3) {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 10.0;
                                    for &cand in row {
                                        let preview = M3Scheme::from_seed(cand, self.dark_mode, dyn_rgb);
                                        let active = self.seed == cand;
                                        let card_w = 88.0;
                                        let (rect, resp) = ui.allocate_exact_size(
                                            Vec2::new(card_w, 82.0),
                                            Sense::click(),
                                        );
                                        let bg = if active {
                                            scheme.secondary_container
                                        } else if resp.hovered() {
                                            state_layer(scheme.surface_container, scheme.on_surface, 0.08)
                                        } else {
                                            scheme.surface_container
                                        };
                                        let p = ui.painter();
                                        p.rect_filled(rect, CornerRadius::same(18), bg);
                                        if active {
                                            p.rect_stroke(
                                                rect,
                                                CornerRadius::same(18),
                                                Stroke::new(2.0, scheme.primary),
                                                egui::StrokeKind::Inside,
                                            );
                                        }

                                        // Dual-tone Material You circular preview swatch
                                        let center = egui::Pos2::new(rect.center().x, rect.top() + 31.0);
                                        let r = 18.0;
                                        p.circle_filled(center, r, preview.primary_container);
                                        p.circle_filled(center + Vec2::new(-5.0, -4.0), r * 0.56, preview.primary);
                                        p.circle_filled(center + Vec2::new(6.0, 5.0), r * 0.44, preview.tertiary);
                                        if active {
                                            p.circle_filled(center, 9.0, preview.primary);
                                            icons::draw_check(
                                                p,
                                                egui::Rect::from_center_size(center, Vec2::splat(16.0)),
                                                preview.on_primary,
                                            );
                                        }

                                        p.text(
                                            egui::Pos2::new(rect.center().x, rect.bottom() - 14.0),
                                            egui::Align2::CENTER_CENTER,
                                            cand.label(),
                                            egui::FontId::proportional(11.5),
                                            if active {
                                                scheme.on_secondary_container
                                            } else {
                                                scheme.on_surface_variant
                                            },
                                        );

                                        if resp.clicked() {
                                            self.seed = cand;
                                            self.theme_dirty = true;
                                        }
                                    }
                                });
                                ui.add_space(10.0);
                            }
                        });
                });
            });

        if close {
            self.show_theme_sheet = false;
        }
    }
}

impl eframe::App for TgGuiApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.drain_events(&ctx);

        if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::K)) {
            self.focus_search = true;
        }
        if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::L)) {
            self.dark_mode = !self.dark_mode;
            self.theme_dirty = true;
        }
        if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::T)) {
            self.show_theme_sheet = !self.show_theme_sheet;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.show_theme_sheet {
                self.show_theme_sheet = false;
            } else if self.lightbox_msg_id.is_some() {
                self.lightbox_msg_id = None;
            } else if self.forward_modal.is_some() {
                self.forward_modal = None;
            } else if self.show_chat_search {
                self.show_chat_search = false;
                self.chat_search_query.clear();
                self.chat_search_results = None;
            } else if self.compose_mode != ComposeMode::New {
                self.compose_mode = ComposeMode::New;
                self.input_text.clear();
            } else if !self.search.is_empty() {
                self.search.clear();
            }
        }

        let dyn_rgb = self.wallpaper_seed.as_ref().map(|w| w.rgb);
        let scheme = M3Scheme::from_seed(self.seed, self.dark_mode, dyn_rgb);
        if self.theme_dirty {
            scheme.apply_to_egui(&ctx);
            self.theme_dirty = false;
        }

        if self.auth_screen != AuthScreen::Ready {
            self.render_auth_screen(ui, &scheme);
            return;
        }

        // Material 3 Expressive Left Navigation Rail (74px)
        let unread_total = self.dialogs.iter().filter(|d| d.unread > 0).count();
        egui::Panel::left("nav_rail")
            .exact_size(74.0)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(scheme.surface)
                    .inner_margin(Margin {
                        left: 10,
                        right: 4,
                        top: 12,
                        bottom: 12,
                    }),
            )
            .show(ui, |ui| {
                egui::Frame::new()
                    .fill(scheme.surface_container_low)
                    .corner_radius(CornerRadius::same(24))
                    .shadow(floating_shadow(scheme.dark))
                    .inner_margin(Margin::symmetric(0, 14))
                    .show(ui, |ui| {
                        ui.set_min_height(ui.available_height());
                        ui.set_width(ui.available_width());
                        ui.vertical_centered(|ui| {
                            // Top M3 Expressive Squircle Brand FAB (tertiary_container)
                            if icons::icon_button(
                                ui,
                                44.0,
                                15,
                                "Telegram · Search chats (Ctrl+K)",
                                scheme.tertiary_container,
                                state_layer(scheme.tertiary_container, scheme.on_tertiary_container, 0.10),
                                scheme.on_tertiary_container,
                                icons::draw_send,
                            )
                            .clicked()
                            {
                                self.focus_search = true;
                            }

                            ui.add_space(18.0);

                            // M3 Navigation Rail Destinations with animated pill active indicators
                            for (idx, (tab, label)) in [
                                (ChatFilter::All, "All"),
                                (ChatFilter::Unread, "Unread"),
                                (ChatFilter::Groups, "Groups"),
                                (ChatFilter::Channels, "Channels"),
                            ]
                            .into_iter()
                            .enumerate()
                            {
                                let active = self.filter == tab;
                                let raw_t = ctx.animate_bool_with_time(
                                    ui.make_persistent_id(("rail_tab", idx)),
                                    active,
                                    0.18,
                                );
                                let t = emphasized_ease(raw_t);

                                let (item_rect, resp) = ui.allocate_exact_size(
                                    Vec2::new(56.0, 50.0),
                                    Sense::click(),
                                );
                                let pill_rect = egui::Rect::from_center_size(
                                    egui::Pos2::new(item_rect.center().x, item_rect.top() + 16.0),
                                    Vec2::new(34.0 + 18.0 * t, 30.0),
                                );
                                let p = ui.painter();
                                if t > 0.01 {
                                    p.rect_filled(
                                        pill_rect,
                                        CornerRadius::same(15),
                                        lerp_color(Color32::TRANSPARENT, scheme.secondary_container, t),
                                    );
                                } else if resp.hovered() {
                                    p.rect_filled(
                                        egui::Rect::from_center_size(
                                            pill_rect.center(),
                                            Vec2::new(50.0, 30.0),
                                        ),
                                        CornerRadius::same(15),
                                        state_layer(scheme.surface_container_low, scheme.on_surface, 0.08),
                                    );
                                }

                                let icon_fg = lerp_color(
                                    scheme.on_surface_variant,
                                    scheme.on_secondary_container,
                                    t,
                                );
                                let icon_rect = egui::Rect::from_center_size(
                                    pill_rect.center(),
                                    Vec2::splat(22.0),
                                );
                                match tab {
                                    ChatFilter::All => icons::draw_rail_chats(p, icon_rect, icon_fg, active),
                                    ChatFilter::Unread => icons::draw_rail_unread(p, icon_rect, icon_fg, active),
                                    ChatFilter::Groups => icons::draw_rail_groups(p, icon_rect, icon_fg, active),
                                    ChatFilter::Channels => icons::draw_rail_channels(p, icon_rect, icon_fg, active),
                                }

                                // Live pill badge on Unread rail destination
                                if tab == ChatFilter::Unread && unread_total > 0 {
                                    let badge_text = if unread_total > 99 {
                                        "99+".to_string()
                                    } else {
                                        unread_total.to_string()
                                    };
                                    let badge_pos = egui::Pos2::new(
                                        pill_rect.right() - 6.0,
                                        pill_rect.top() + 4.0,
                                    );
                                    let badge_rect = egui::Rect::from_center_size(
                                        badge_pos,
                                        Vec2::new((badge_text.len() as f32 * 6.0 + 8.0).max(16.0), 14.0),
                                    );
                                    p.rect_filled(badge_rect, CornerRadius::same(7), scheme.primary);
                                    p.text(
                                        badge_rect.center(),
                                        egui::Align2::CENTER_CENTER,
                                        badge_text,
                                        bold_font(9.5),
                                        scheme.on_primary,
                                    );
                                }

                                p.text(
                                    egui::Pos2::new(item_rect.center().x, item_rect.bottom() - 8.0),
                                    egui::Align2::CENTER_CENTER,
                                    label,
                                    if active { bold_font(10.5) } else { egui::FontId::proportional(10.5) },
                                    if active { scheme.on_surface } else { scheme.on_surface_variant },
                                );

                                if resp.clicked() {
                                    self.filter = tab;
                                }
                                ui.add_space(6.0);
                            }

                            // Bottom-anchored Material You Theme & Utility Controls
                            ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.y = 8.0;
                                if icons::icon_button(
                                    ui,
                                    36.0,
                                    18,
                                    "Refresh chats",
                                    Color32::TRANSPARENT,
                                    state_layer(scheme.surface_container_low, scheme.on_surface, 0.08),
                                    scheme.on_surface_variant,
                                    icons::draw_refresh,
                                )
                                .clicked()
                                {
                                    let _ = self.cmd_tx.send(TgCmd::LoadDialogs);
                                }

                                if icons::icon_button(
                                    ui,
                                    36.0,
                                    18,
                                    "Toggle Dark / Light (Ctrl+L)",
                                    Color32::TRANSPARENT,
                                    state_layer(scheme.surface_container_low, scheme.on_surface, 0.08),
                                    scheme.on_surface_variant,
                                    if self.dark_mode { icons::draw_sun } else { icons::draw_moon },
                                )
                                .clicked()
                                {
                                    self.dark_mode = !self.dark_mode;
                                    self.theme_dirty = true;
                                }

                                let (pal_rect, pal_resp) = ui.allocate_exact_size(
                                    Vec2::splat(40.0),
                                    Sense::click(),
                                );
                                let pal_bg = if self.show_theme_sheet {
                                    scheme.secondary_container
                                } else if pal_resp.hovered() {
                                    state_layer(scheme.surface_container_low, scheme.on_surface, 0.08)
                                } else {
                                    Color32::TRANSPARENT
                                };
                                if pal_bg != Color32::TRANSPARENT {
                                    ui.painter()
                                        .rect_filled(pal_rect, CornerRadius::same(20), pal_bg);
                                }
                                icons::draw_rail_palette(
                                    ui.painter(),
                                    pal_rect,
                                    scheme.primary,
                                    scheme.tertiary,
                                    if self.show_theme_sheet {
                                        scheme.on_secondary_container
                                    } else {
                                        scheme.outline_variant
                                    },
                                );
                                if pal_resp
                                    .on_hover_text(format!(
                                        "Material You Theme: {} (Ctrl+T)",
                                        self.seed.label()
                                    ))
                                    .clicked()
                                {
                                    self.show_theme_sheet = !self.show_theme_sheet;
                                }
                            });
                        });
                    });
            });

        // Left Material You Floating Dialogs Card
        let mut avatars_to_fetch: Vec<(PeerRef, PeerId)> = Vec::new();
        egui::Panel::left("dialogs_panel")
            .default_size(312.0)
            .min_size(250.0)
            .max_size(420.0)
            .frame(
                egui::Frame::new()
                    .fill(scheme.surface)
                    .inner_margin(Margin {
                        left: 6,
                        right: 6,
                        top: 12,
                        bottom: 12,
                    }),
            )
            .show(ui, |ui| {
                egui::Frame::new()
                    .fill(scheme.surface_container_low)
                    .corner_radius(CornerRadius::same(24))
                    .shadow(floating_shadow(scheme.dark))
                    .inner_margin(Margin::symmetric(12, 14))
                    .show(ui, |ui| {
                        ui.set_min_height(ui.available_height());

                        ui.horizontal(|ui| {
                            let dot_rect = ui.allocate_space(Vec2::splat(10.0)).1;
                            ui.painter()
                                .circle_filled(dot_rect.center(), 4.5, scheme.online);
                            let heading = match self.filter {
                                ChatFilter::All => "Chats",
                                ChatFilter::Unread => "Unread",
                                ChatFilter::Groups => "Groups",
                                ChatFilter::Channels => "Channels",
                            };
                            ui.label(
                                RichText::new(heading)
                                    .font(bold_font(19.5))
                                    .color(scheme.on_surface),
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let chip_resp = egui::Frame::new()
                                    .fill(scheme.secondary_container)
                                    .corner_radius(CornerRadius::same(12))
                                    .inner_margin(Margin::symmetric(9, 3))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new(self.seed.label())
                                                .size(11.0)
                                                .color(scheme.on_secondary_container),
                                        );
                                    })
                                    .response
                                    .interact(Sense::click())
                                    .on_hover_text("Open Material You palette (Ctrl+T)");
                                if chip_resp.clicked() {
                                    self.show_theme_sheet = !self.show_theme_sheet;
                                }
                            });
                        });

                        ui.add_space(10.0);

                        egui::Frame::new()
                            .fill(scheme.surface_container_high)
                            .corner_radius(CornerRadius::same(22))
                            .inner_margin(Margin::symmetric(12, 7))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let icon_rect = ui.allocate_space(Vec2::splat(18.0)).1;
                                    icons::draw_search(
                                        ui.painter(),
                                        icon_rect,
                                        scheme.on_surface_variant,
                                    );
                                    let resp = ui.add(
                                        egui::TextEdit::singleline(&mut self.search)
                                            .frame(egui::Frame::NONE)
                                            .hint_text("Search chats (Ctrl+K)")
                                            .desired_width(ui.available_width() - 22.0),
                                    );
                                    if self.focus_search {
                                        resp.request_focus();
                                        self.focus_search = false;
                                    }
                                    if !self.search.is_empty()
                                        && icons::icon_button(
                                            ui,
                                            18.0,
                                            9,
                                            "Clear",
                                            Color32::TRANSPARENT,
                                            state_layer(scheme.surface_container_high, scheme.on_surface, 0.10),
                                            scheme.on_surface_variant,
                                            icons::draw_close,
                                        )
                                        .clicked()
                                    {
                                        self.search.clear();
                                    }
                                });
                            });

                        ui.add_space(10.0);

                        let q = self.search.to_lowercase();
                        let mut open_req = None;

                        egui::ScrollArea::vertical()
                            .id_salt("dialogs_scroll")
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 4.0;
                                for d in &self.dialogs {
                                    if !q.is_empty() && !d.title.to_lowercase().contains(&q) {
                                        continue;
                                    }
                                    let matches_filter = match self.filter {
                                        ChatFilter::All => true,
                                        ChatFilter::Unread => d.unread > 0,
                                        ChatFilter::Groups => d.kind == ChatKind::Group,
                                        ChatFilter::Channels => d.kind == ChatKind::Channel,
                                    };
                                    if !matches_filter {
                                        continue;
                                    }

                                    let selected = self.active_peer == Some(d.peer_id);
                                    let raw_sel = ctx.animate_bool_with_time(
                                        ui.make_persistent_id(("dialog_sel", d.peer_id)),
                                        selected,
                                        0.20,
                                    );
                                    let sel_t = emphasized_ease(raw_sel);
                                    let card_r = (16.0 + 6.0 * sel_t).round() as u8;
                                    let bg = lerp_color(
                                        Color32::TRANSPARENT,
                                        scheme.primary_container,
                                        sel_t,
                                    );
                                    let title_fg = lerp_color(
                                        scheme.on_surface,
                                        scheme.on_primary_container,
                                        sel_t,
                                    );
                                    let sub_fg = lerp_color(
                                        scheme.on_surface_variant,
                                        scheme.on_primary_container.gamma_multiply(0.82),
                                        sel_t,
                                    );

                                    let av_tex = self.avatar_textures.get(&d.peer_id);
                                    let av_cutout = lerp_color(
                                        scheme.surface_container_low,
                                        scheme.primary_container,
                                        sel_t,
                                    );
                                    let resp = egui::Frame::new()
                                        .fill(bg)
                                        .corner_radius(CornerRadius::same(card_r))
                                        .inner_margin(Margin::symmetric(10, 8))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.horizontal(|ui| {
                                                let seed = d.peer_id.bare_id().unwrap_or(0) as u64;
                                                icons::draw_avatar_with_status(
                                                    ui,
                                                    42.0,
                                                    &d.title,
                                                    seed,
                                                    &scheme,
                                                    av_tex,
                                                    d.is_online,
                                                    av_cutout,
                                                );
                                                ui.add_space(6.0);
                                                ui.vertical(|ui| {
                                                    ui.horizontal(|ui| {
                                                        let pin = if d.pinned { "• " } else { "" };
                                                        ui.label(
                                                            RichText::new(format!(
                                                                "{pin}{}",
                                                                truncate(&d.title, 20)
                                                            ))
                                                            .font(bold_font(14.0))
                                                            .color(title_fg),
                                                        );
                                                        ui.with_layout(
                                                            egui::Layout::right_to_left(
                                                                egui::Align::Center,
                                                            ),
                                                            |ui| {
                                                                ui.label(
                                                                    RichText::new(&d.time_str)
                                                                        .size(11.5)
                                                                        .color(sub_fg),
                                                                );
                                                            },
                                                        );
                                                    });
                                                    ui.add_space(2.0);
                                                    ui.horizontal(|ui| {
                                                        ui.label(
                                                            RichText::new(truncate(&d.preview, 26))
                                                                .size(12.5)
                                                                .color(sub_fg),
                                                        );
                                                        if d.unread > 0 {
                                                            ui.with_layout(
                                                                egui::Layout::right_to_left(
                                                                    egui::Align::Center,
                                                                ),
                                                                |ui| {
                                                                    egui::Frame::new()
                                                                        .fill(scheme.primary)
                                                                        .corner_radius(
                                                                            CornerRadius::same(10),
                                                                        )
                                                                        .inner_margin(
                                                                            Margin::symmetric(7, 1),
                                                                        )
                                                                        .show(ui, |ui| {
                                                                            ui.label(
                                                                                RichText::new(
                                                                                    d.unread
                                                                                        .to_string(),
                                                                                )
                                                                                .size(11.0)
                                                                                .strong()
                                                                                .color(
                                                                                    scheme
                                                                                        .on_primary,
                                                                                ),
                                                                            );
                                                                        });
                                                                },
                                                            );
                                                        }
                                                    });
                                                });
                                            });
                                        })
                                        .response
                                        .interact(Sense::click());

                                    if ui.is_rect_visible(resp.rect)
                                        && !self.avatar_textures.contains_key(&d.peer_id)
                                        && !self.requested_avatars.contains(&d.peer_id)
                                    {
                                        avatars_to_fetch.push((d.peer_ref, d.peer_id));
                                    }
                                    if !selected && resp.hovered() {
                                        ui.painter().rect_filled(
                                            resp.rect,
                                            CornerRadius::same(card_r),
                                            state_layer(
                                                Color32::TRANSPARENT,
                                                scheme.on_surface,
                                                0.08,
                                            ),
                                        );
                                    }
                                    if resp.clicked() {
                                        open_req = Some((d.peer_ref, d.peer_id, d.title.clone()));
                                    }
                                }
                            });

                        if let Some((peer_ref, peer_id, title)) = open_req {
                            self.active_peer = Some(peer_id);
                            self.compose_mode = ComposeMode::New;
                            self.show_chat_search = false;
                            self.chat_search_results = None;
                            self.hovered_msg_id = None;
                            self.hover_bar_rect = None;
                            self.scrolled_up = false;
                            self.scroll_to_bottom = true;
                            if !self.messages.contains_key(&peer_id) {
                                self.loading_chat.insert(peer_id);
                            }
                            self.status = format!("Opened {title}");
                            let _ = self.cmd_tx.send(TgCmd::OpenChat { peer_ref, peer_id });
                            if !self.peer_info.contains_key(&peer_id) {
                                let _ = self.cmd_tx.send(TgCmd::LoadPeerInfo { peer_ref, peer_id });
                            }
                        }
                    });
            });

        for (pr, pid) in avatars_to_fetch {
            self.request_avatar_if_needed(Some(pr), pid);
        }

        // Right Profile / Chat Info Drawer (must be added before CentralPanel)
        if let Some(ap) = self.active_peer
            && let Some(dialog) = self.dialogs.iter().find(|d| d.peer_id == ap).cloned()
        {
            self.render_info_drawer(ui, &scheme, &dialog);
        }

        // Main Chat Surface with Mochy Ambient GPU Glow
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(scheme.surface))
            .show(ui, |ui| {
                let chat_rect = ui.max_rect();
                let glow_accent = if let Some(ap) = self.active_peer {
                    let seed = ap.bare_id().unwrap_or(0) as u64;
                    scheme.avatar_colors(seed).1
                } else {
                    scheme.primary
                };
                draw_ambient_glow(
                    ui.painter(),
                    chat_rect,
                    scheme.surface,
                    glow_accent,
                    scheme.tertiary,
                    scheme.dark,
                );

                let Some(active_peer) = self.active_peer else {
                    ui.centered_and_justified(|ui| {
                        egui::Frame::new()
                            .fill(scheme.surface_container)
                            .corner_radius(CornerRadius::same(24))
                            .inner_margin(Margin::symmetric(28, 18))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new("Select a conversation to start messaging")
                                        .size(15.0)
                                        .color(scheme.on_surface_variant),
                                );
                            });
                    });
                    return;
                };

                let Some(dialog) = self.dialogs.iter().find(|d| d.peer_id == active_peer).cloned()
                else {
                    return;
                };

                // Floating Pill Top Chat Header (click avatar/title to toggle Info Drawer!)
                egui::Frame::new()
                    .inner_margin(Margin {
                        left: 14,
                        right: 14,
                        top: 12,
                        bottom: 4,
                    })
                    .show(ui, |ui| {
                        egui::Frame::new()
                            .fill(scheme.surface_container_low.gamma_multiply(0.95))
                            .corner_radius(CornerRadius::same(24))
                            .shadow(floating_shadow(scheme.dark))
                            .inner_margin(Margin::symmetric(16, 10))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let seed = dialog.peer_id.bare_id().unwrap_or(0) as u64;
                                    let av = self.avatar_textures.get(&dialog.peer_id);
                                    let info = self.peer_info.get(&active_peer);
                                    let online = info.map(|i| i.is_online).unwrap_or(dialog.is_online);
                                    let hdr = ui
                                        .horizontal(|ui| {
                                            icons::draw_avatar_with_status(
                                                ui,
                                                38.0,
                                                &dialog.title,
                                                seed,
                                                &scheme,
                                                av,
                                                online,
                                                scheme.surface_container_low,
                                            );
                                            ui.add_space(6.0);
                                            ui.vertical(|ui| {
                                                ui.label(
                                                    RichText::new(&dialog.title)
                                                        .font(bold_font(16.0))
                                                        .color(scheme.on_surface),
                                                );
                                                let subtitle = info
                                                    .map(|i| {
                                                        if let Some(c) = i.members_count {
                                                            format!("{} · {c} members", i.status_text)
                                                        } else {
                                                            i.status_text.clone()
                                                        }
                                                    })
                                                    .unwrap_or_else(|| dialog.status_text.clone());
                                                ui.label(
                                                    RichText::new(subtitle).size(12.0).color(if online {
                                                        scheme.online
                                                    } else {
                                                        scheme.on_surface_variant
                                                    }),
                                                );
                                            });
                                        })
                                        .response
                                        .interact(Sense::click())
                                        .on_hover_text("Click to open Chat / User Info");

                                    if hdr.clicked() {
                                        self.show_info = !self.show_info;
                                        if self.show_info && !self.peer_info.contains_key(&active_peer) {
                                            let _ = self.cmd_tx.send(TgCmd::LoadPeerInfo {
                                                peer_ref: dialog.peer_ref,
                                                peer_id: dialog.peer_id,
                                            });
                                        }
                                    }

                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if icons::icon_button(
                                            ui,
                                            32.0,
                                            16,
                                            "Chat / User Info",
                                            if self.show_info {
                                                scheme.secondary_container
                                            } else {
                                                Color32::TRANSPARENT
                                            },
                                            scheme.surface_container_high,
                                            if self.show_info {
                                                scheme.on_secondary_container
                                            } else {
                                                scheme.on_surface_variant
                                            },
                                            icons::draw_info,
                                        )
                                        .clicked()
                                        {
                                            self.show_info = !self.show_info;
                                            if self.show_info && !self.peer_info.contains_key(&active_peer) {
                                                let _ = self.cmd_tx.send(TgCmd::LoadPeerInfo {
                                                    peer_ref: dialog.peer_ref,
                                                    peer_id: dialog.peer_id,
                                                });
                                            }
                                        }

                                        if icons::icon_button(
                                            ui,
                                            32.0,
                                            16,
                                            "Search in this chat",
                                            if self.show_chat_search {
                                                scheme.secondary_container
                                            } else {
                                                Color32::TRANSPARENT
                                            },
                                            scheme.surface_container_high,
                                            scheme.on_surface_variant,
                                            icons::draw_search,
                                        )
                                        .clicked()
                                        {
                                            self.show_chat_search = !self.show_chat_search;
                                            if !self.show_chat_search {
                                                self.chat_search_query.clear();
                                                self.chat_search_results = None;
                                            }
                                        }

                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("Load older")
                                                        .size(12.0)
                                                        .color(scheme.on_secondary_container),
                                                )
                                                .fill(scheme.secondary_container)
                                                .corner_radius(CornerRadius::same(16)),
                                            )
                                            .clicked()
                                            && let Some(first) =
                                                self.messages.get(&active_peer).and_then(|v| v.first())
                                        {
                                            let _ = self.cmd_tx.send(TgCmd::LoadOlder {
                                                peer_ref: dialog.peer_ref,
                                                peer_id: dialog.peer_id,
                                                offset_id: first.id,
                                            });
                                        }
                                    });
                                });

                                // Optional in-chat search bar
                                if self.show_chat_search {
                                    ui.add_space(8.0);
                                    ui.horizontal(|ui| {
                                        let resp = ui.add(
                                            egui::TextEdit::singleline(&mut self.chat_search_query)
                                                .hint_text("Search messages in this chat (Enter)...")
                                                .desired_width(ui.available_width() - 80.0),
                                        );
                                        let go = ui.button("Find").clicked()
                                            || (resp.lost_focus()
                                                && ui.input(|i| i.key_pressed(egui::Key::Enter)));
                                        if go && !self.chat_search_query.trim().is_empty() {
                                            let _ = self.cmd_tx.send(TgCmd::SearchInChat {
                                                peer_ref: dialog.peer_ref,
                                                peer_id: dialog.peer_id,
                                                query: self.chat_search_query.trim().to_string(),
                                            });
                                        }
                                    });
                                }
                            });
                    });

                let compose_h = if self.compose_mode != ComposeMode::New { 116.0 } else { 86.0 };
                let scroll_h = (ui.available_height() - compose_h).max(120.0);

                let msgs = self
                    .chat_search_results
                    .clone()
                    .unwrap_or_else(|| self.messages.get(&active_peer).cloned().unwrap_or_default());

                let mut action_reply = None;
                let mut action_edit = None;
                let mut action_delete = None;
                let mut action_open_media: Option<(i32, bool)> = None;
                let mut action_lightbox = None;
                let mut action_react: Option<(i32, String, bool)> = None;
                let mut action_forward = None;
                let mut action_pin = None;
                let mut sender_avatars_to_fetch: Vec<PeerId> = Vec::new();
                let mut hovered_target: Option<(egui::Rect, ChatMessage)> = None;
                let mut locked_hover_target: Option<(egui::Rect, ChatMessage)> = None;
                let modal_open = self.show_theme_sheet
                    || self.forward_modal.is_some()
                    || self.lightbox_msg_id.is_some();
                let pointer_pos = if modal_open {
                    None
                } else {
                    ctx.pointer_hover_pos()
                };
                let pointer_on_bar = pointer_pos.is_some_and(|p| {
                    self.hover_bar_rect
                        .is_some_and(|r| r.expand(10.0).contains(p))
                });
                let mut trigger_load_older = false;
                let mut scroll_area_rect = egui::Rect::NOTHING;

                let is_loading_initial =
                    self.loading_chat.contains(&active_peer) && msgs.is_empty();

                egui::Frame::new()
                    .inner_margin(Margin::symmetric(18, 6))
                    .show(ui, |ui| {
                        if is_loading_initial {
                            ui.allocate_ui(Vec2::new(ui.available_width(), scroll_h), |ui| {
                                ui.centered_and_justified(|ui| {
                                    egui::Frame::new()
                                        .fill(scheme.surface_container)
                                        .corner_radius(CornerRadius::same(20))
                                        .inner_margin(Margin::symmetric(20, 12))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.spinner();
                                                ui.label(
                                                    RichText::new("Loading messages...")
                                                        .size(14.0)
                                                        .color(scheme.on_surface_variant),
                                                );
                                            });
                                        });
                                });
                            });
                            return;
                        }

                        let scroll_out = egui::ScrollArea::vertical()
                            .id_salt(("msgs_scroll", active_peer))
                            .max_height(scroll_h)
                            .auto_shrink([false, false])
                            .stick_to_bottom(!self.scrolled_up)
                            .show(ui, |ui| {
                                if self.loading_older.contains(&active_peer) {
                                    ui.vertical_centered(|ui| {
                                        ui.horizontal(|ui| {
                                            ui.spinner();
                                            ui.label(
                                                RichText::new("Loading older messages...")
                                                    .size(12.0)
                                                    .color(scheme.on_surface_variant),
                                            );
                                        });
                                    });
                                    ui.add_space(6.0);
                                }

                                let mut prev_day: Option<String> = None;

                                for (idx, m) in msgs.iter().enumerate() {
                                    let day = date_label(m.timestamp);
                                    if prev_day.as_deref() != Some(day.as_str()) {
                                        ui.add_space(6.0);
                                        ui.vertical_centered(|ui| {
                                            egui::Frame::new()
                                                .fill(scheme.secondary_container)
                                                .corner_radius(CornerRadius::same(12))
                                                .inner_margin(Margin::symmetric(12, 3))
                                                .show(ui, |ui| {
                                                    ui.label(
                                                        RichText::new(&day)
                                                            .size(11.5)
                                                            .color(scheme.on_secondary_container),
                                                    );
                                                });
                                        });
                                        ui.add_space(8.0);
                                        prev_day = Some(day);
                                    }

                                    let grouped_with_prev = idx > 0 && {
                                        let prev = &msgs[idx - 1];
                                        prev.outgoing == m.outgoing
                                            && prev.sender == m.sender
                                            && (m.timestamp - prev.timestamp).abs() <= 180
                                    };
                                    let grouped_with_next = idx + 1 < msgs.len() && {
                                        let next = &msgs[idx + 1];
                                        next.outgoing == m.outgoing
                                            && next.sender == m.sender
                                            && (next.timestamp - m.timestamp).abs() <= 180
                                    };

                                    let rounding = if m.outgoing {
                                        CornerRadius {
                                            nw: 18,
                                            ne: if grouped_with_prev { 6 } else { 18 },
                                            sw: 18,
                                            se: if grouped_with_next { 6 } else { 4 },
                                        }
                                    } else {
                                        CornerRadius {
                                            nw: if grouped_with_prev { 6 } else { 18 },
                                            ne: 18,
                                            sw: if grouped_with_next { 6 } else { 4 },
                                            se: 18,
                                        }
                                    };

                                    let is_sticker = m.media_kind == MediaKind::Sticker
                                        && self.media_textures.contains_key(&m.id);
                                    let bubble_bg = if is_sticker {
                                        Color32::TRANSPARENT
                                    } else if m.outgoing {
                                        scheme.primary_container
                                    } else {
                                        scheme.surface_container
                                    };
                                    let text_fg = if m.outgoing {
                                        scheme.on_primary_container
                                    } else {
                                        scheme.on_surface
                                    };
                                    let meta_fg = if m.outgoing {
                                        scheme.on_primary_container.gamma_multiply(0.72)
                                    } else {
                                        scheme.on_surface_variant
                                    };
                                    let max_w = (ui.available_width() * 0.64).clamp(220.0, 500.0);

                                    // Compute tight intrinsic max width so outgoing & photo bubbles never stretch to max_w
                                    let mut desired_w: f32 = 88.0;
                                    if !m.text.is_empty() {
                                        let tw = ui.fonts_mut(|f| {
                                            f.layout_no_wrap(
                                                m.text.clone(),
                                                egui::FontId::proportional(14.5),
                                                text_fg,
                                            )
                                            .size()
                                            .x
                                        });
                                        desired_w = desired_w.max(tw + 6.0);
                                    }
                                    if !m.outgoing && !grouped_with_prev && !is_sticker {
                                        let sw = ui.fonts_mut(|f| {
                                            f.layout_no_wrap(
                                                m.sender.clone(),
                                                egui::FontId::proportional(12.5),
                                                text_fg,
                                            )
                                            .size()
                                            .x
                                        });
                                        desired_w = desired_w.max(sw + 6.0);
                                    }
                                    if let Some(tex) = self.media_textures.get(&m.id) {
                                        let sz = tex.resolution_vec2();
                                        let max_dim = if is_sticker { 145.0 } else { 320.0 };
                                        let scale = (max_dim / sz.x).min(260.0 / sz.y).min(1.0);
                                        desired_w = desired_w.max(sz.x * scale + 2.0);
                                    } else if m.media_label.is_some() || m.reply_to_id.is_some() {
                                        desired_w = desired_w.max(220.0);
                                    }
                                    if !m.reactions.is_empty() {
                                        desired_w =
                                            desired_w.max(m.reactions.len() as f32 * 46.0 + 70.0);
                                    }
                                    let tight_w = desired_w.min(max_w);

                                    let row_layout = if m.outgoing {
                                        egui::Layout::right_to_left(egui::Align::TOP)
                                    } else {
                                        egui::Layout::left_to_right(egui::Align::TOP)
                                    };

                                    let bubble_rect = ui
                                        .with_layout(row_layout, |ui| {
                                            // Incoming message avatar column (32px, shown on last message of group)
                                            if !m.outgoing {
                                                if !grouped_with_next {
                                                    let spid = m.sender_peer_id.unwrap_or(dialog.peer_id);
                                                    let av_tex = self.avatar_textures.get(&spid);
                                                    icons::draw_avatar(
                                                        ui,
                                                        32.0,
                                                        &m.sender,
                                                        m.sender_color_seed,
                                                        &scheme,
                                                        av_tex,
                                                    );
                                                } else {
                                                    ui.add_space(32.0);
                                                }
                                                ui.add_space(4.0);
                                            }

                                            // Compact intrinsic-width bubble (NEVER stretches to max_w!)
                                            let b_resp = egui::Frame::new()
                                                .fill(bubble_bg)
                                                .corner_radius(rounding)
                                                .inner_margin(if is_sticker {
                                                    Margin::same(4)
                                                } else {
                                                    Margin::symmetric(13, 8)
                                                })
                                                .show(ui, |ui| {
                                                    ui.with_layout(
                                                        egui::Layout::top_down(egui::Align::LEFT),
                                                        |ui| {
                                                            ui.set_max_width(tight_w);
                                                                // Sender name (first msg in incoming group)
                                                                if !m.outgoing && !grouped_with_prev && !is_sticker {
                                                                    ui.label(
                                                                        RichText::new(&m.sender)
                                                                            .size(12.5)
                                                                            .strong()
                                                                            .color(scheme.sender_color(
                                                                                m.sender_color_seed,
                                                                            )),
                                                                    );
                                                                }

                                                                // Clean Reply quote with 3px vertical accent bar
                                                                if let Some(rid) = m.reply_to_id {
                                                                    let (q_sender, q_body) = msgs
                                                                        .iter()
                                                                        .find(|x| x.id == rid)
                                                                        .map(|x| {
                                                                            let body = if !x.text.is_empty() {
                                                                                truncate(&x.text, 48)
                                                                            } else {
                                                                                x.media_label
                                                                                    .clone()
                                                                                    .unwrap_or_else(|| "Media".to_string())
                                                                            };
                                                                            (x.sender.clone(), body)
                                                                        })
                                                                        .unwrap_or_else(|| {
                                                                            ("Reply".to_string(), format!("msg #{rid}"))
                                                                        });
                                                                    egui::Frame::new()
                                                                        .fill(scheme.tertiary_container.gamma_multiply(0.75))
                                                                        .corner_radius(CornerRadius::same(8))
                                                                        .inner_margin(Margin::symmetric(8, 4))
                                                                        .show(ui, |ui| {
                                                                            ui.horizontal(|ui| {
                                                                                let bar = ui.allocate_space(Vec2::new(3.0, 26.0)).1;
                                                                                ui.painter().rect_filled(
                                                                                    bar,
                                                                                    CornerRadius::same(2),
                                                                                    scheme.tertiary,
                                                                                );
                                                                                ui.vertical(|ui| {
                                                                                    ui.label(
                                                                                        RichText::new(q_sender)
                                                                                            .size(11.5)
                                                                                            .strong()
                                                                                            .color(scheme.on_tertiary_container),
                                                                                    );
                                                                                    ui.label(
                                                                                        RichText::new(q_body)
                                                                                            .size(11.5)
                                                                                            .color(
                                                                                                scheme
                                                                                                    .on_tertiary_container
                                                                                                    .gamma_multiply(0.85),
                                                                                            ),
                                                                                    );
                                                                                });
                                                                            });
                                                                        });
                                                                    ui.add_space(4.0);
                                                                }

                                                                // Rich Media Content
                                                                if let Some(tex) = self.media_textures.get(&m.id) {
                                                                    let sz = tex.resolution_vec2();
                                                                    let max_dim = if is_sticker { 145.0 } else { 320.0 };
                                                                    let scale = (max_dim / sz.x)
                                                                        .min(260.0 / sz.y)
                                                                        .min(1.0);
                                                                    let img_resp = ui
                                                                        .add(
                                                                            egui::Image::new((
                                                                                tex.id(),
                                                                                sz * scale,
                                                                            ))
                                                                            .corner_radius(CornerRadius::same(12))
                                                                            .sense(Sense::click()),
                                                                        )
                                                                        .on_hover_text(if m.media_kind == MediaKind::Video {
                                                                            "Click to play video"
                                                                        } else {
                                                                            "Click to preview"
                                                                        });
                                                                    if img_resp.clicked() {
                                                                        if m.media_kind == MediaKind::Video {
                                                                            action_open_media = Some((m.id, false));
                                                                        } else {
                                                                            action_lightbox = Some(m.id);
                                                                        }
                                                                    }
                                                                    if m.media_kind == MediaKind::Video
                                                                        && let Some(ref lbl) = m.media_label
                                                                    {
                                                                        ui.label(
                                                                            RichText::new(format!("▶ {lbl}"))
                                                                                .size(12.0)
                                                                                .color(meta_fg),
                                                                        );
                                                                    }
                                                                } else if m.has_preview {
                                                                    egui::Frame::new()
                                                                        .fill(scheme.surface_container_high)
                                                                        .corner_radius(CornerRadius::same(12))
                                                                        .inner_margin(Margin::symmetric(12, 8))
                                                                        .show(ui, |ui| {
                                                                            ui.horizontal(|ui| {
                                                                                ui.spinner();
                                                                                ui.label(
                                                                                    RichText::new(
                                                                                        m.media_label
                                                                                            .as_deref()
                                                                                            .unwrap_or("Loading media..."),
                                                                                    )
                                                                                    .size(12.5)
                                                                                    .color(scheme.on_surface_variant),
                                                                                );
                                                                            });
                                                                        });
                                                                } else if m.media_kind == MediaKind::Voice {
                                                                    let lbl = m.media_label.as_deref().unwrap_or("Voice");
                                                                    let btn = egui::Frame::new()
                                                                        .fill(scheme.secondary_container)
                                                                        .corner_radius(CornerRadius::same(16))
                                                                        .inner_margin(Margin::symmetric(10, 6))
                                                                        .show(ui, |ui| {
                                                                            ui.horizontal(|ui| {
                                                                                let ir = ui.allocate_space(Vec2::splat(22.0)).1;
                                                                                ui.painter().circle_filled(
                                                                                    ir.center(),
                                                                                    11.0,
                                                                                    scheme.primary,
                                                                                );
                                                                                icons::draw_play(
                                                                                    ui.painter(),
                                                                                    ir,
                                                                                    scheme.on_primary,
                                                                                );
                                                                                ui.label(
                                                                                    RichText::new(lbl)
                                                                                        .size(13.0)
                                                                                        .color(scheme.on_secondary_container),
                                                                                );
                                                                            });
                                                                        })
                                                                        .response
                                                                        .interact(Sense::click());
                                                                    if btn.clicked() {
                                                                        action_open_media = Some((m.id, true));
                                                                    }
                                                                } else if m.media_kind == MediaKind::WebPage {
                                                                    if let Some(ref url) = m.web_url {
                                                                        let title = m.web_title.as_deref().unwrap_or(url);
                                                                        let card = egui::Frame::new()
                                                                            .fill(scheme.surface_container_high)
                                                                            .corner_radius(CornerRadius::same(12))
                                                                            .inner_margin(Margin::symmetric(10, 6))
                                                                            .show(ui, |ui| {
                                                                                ui.label(
                                                                                    RichText::new(title)
                                                                                        .size(13.0)
                                                                                        .strong()
                                                                                        .color(scheme.primary),
                                                                                );
                                                                                ui.label(
                                                                                    RichText::new(truncate(url, 48))
                                                                                        .size(11.5)
                                                                                        .color(scheme.on_surface_variant),
                                                                                );
                                                                            })
                                                                            .response
                                                                            .interact(Sense::click());
                                                                        if card.clicked() {
                                                                            let _ = Command::new("xdg-open").arg(url).spawn();
                                                                        }
                                                                    }
                                                                } else if let Some(ref media) = m.media_label {
                                                                    if m.has_downloadable_media {
                                                                        let btn = egui::Frame::new()
                                                                            .fill(scheme.secondary_container)
                                                                            .corner_radius(CornerRadius::same(12))
                                                                            .inner_margin(Margin::symmetric(10, 6))
                                                                            .show(ui, |ui| {
                                                                                ui.horizontal(|ui| {
                                                                                    let ir = ui.allocate_space(Vec2::splat(16.0)).1;
                                                                                    icons::draw_clip(
                                                                                        ui.painter(),
                                                                                        ir,
                                                                                        scheme.on_secondary_container,
                                                                                    );
                                                                                    ui.label(
                                                                                        RichText::new(media)
                                                                                            .size(13.0)
                                                                                            .color(scheme.on_secondary_container),
                                                                                    );
                                                                                });
                                                                            })
                                                                            .response
                                                                            .interact(Sense::click());
                                                                        if btn.clicked() {
                                                                            action_open_media = Some((m.id, false));
                                                                        }
                                                                    } else {
                                                                        ui.label(
                                                                            RichText::new(media)
                                                                                .size(13.0)
                                                                                .italics()
                                                                                .color(meta_fg),
                                                                        );
                                                                    }
                                                                }

                                                                if !m.text.is_empty() {
                                                                    ui.label(
                                                                        RichText::new(&m.text)
                                                                            .size(14.5)
                                                                            .color(text_fg),
                                                                    );
                                                                }

                                                                // Compact inline reactions + timestamp (NO right_to_left stretching!)
                                                                ui.horizontal(|ui| {
                                                                    ui.spacing_mut().item_spacing.x = 5.0;
                                                                    for r in &m.reactions {
                                                                        let bg = if r.chosen {
                                                                            scheme.primary
                                                                        } else {
                                                                            scheme.surface_container_high
                                                                        };
                                                                        let fg = if r.chosen {
                                                                            scheme.on_primary
                                                                        } else {
                                                                            scheme.on_surface
                                                                        };
                                                                        let sym = icons::safe_reaction_label(&r.emoji);
                                                                        if ui
                                                                            .add(
                                                                                egui::Button::new(
                                                                                    RichText::new(format!(
                                                                                        "{sym} {}",
                                                                                        r.count
                                                                                    ))
                                                                                    .size(11.0)
                                                                                    .color(fg),
                                                                                )
                                                                                .fill(bg)
                                                                                .corner_radius(CornerRadius::same(10)),
                                                                            )
                                                                            .clicked()
                                                                        {
                                                                            action_react = Some((
                                                                                m.id,
                                                                                r.emoji.clone(),
                                                                                r.chosen,
                                                                            ));
                                                                        }
                                                                    }
                                                                    let ts = if m.edited {
                                                                        format!("edited · {}", m.time_str)
                                                                    } else {
                                                                        m.time_str.clone()
                                                                    };
                                                                    ui.label(
                                                                        RichText::new(ts)
                                                                            .size(10.5)
                                                                            .color(meta_fg),
                                                                    );
                                                                });
                                                            },
                                                        );
                                                })
                                                .response;

                                            b_resp.context_menu(|ui| {
                                                if ui.button("Reply").clicked() {
                                                    let preview = if m.text.is_empty() {
                                                        m.media_label.clone().unwrap_or_else(|| "media".to_string())
                                                    } else {
                                                        truncate(&m.text, 40)
                                                    };
                                                    action_reply = Some((m.id, format!("{}: {preview}", m.sender)));
                                                    ui.close();
                                                }
                                                if m.outgoing && ui.button("Edit").clicked() {
                                                    action_edit = Some((m.id, m.text.clone()));
                                                    ui.close();
                                                }
                                                if ui.button("Forward").clicked() {
                                                    action_forward = Some(m.id);
                                                    ui.close();
                                                }
                                                if ui.button("Pin").clicked() {
                                                    action_pin = Some(m.id);
                                                    ui.close();
                                                }
                                                if ui.button("Copy text").clicked() {
                                                    ctx.copy_text(m.text.clone());
                                                    ui.close();
                                                }
                                                if m.has_downloadable_media && ui.button("Open media").clicked() {
                                                    action_open_media = Some((m.id, m.media_kind == MediaKind::Voice));
                                                    ui.close();
                                                }
                                                if ui.button(RichText::new("Delete").color(scheme.error)).clicked() {
                                                    action_delete = Some(m.id);
                                                    ui.close();
                                                }
                                            });

                                            b_resp.rect
                                        })
                                        .inner;

                                    // Request media & sender avatars ONLY for visible rows
                                    if ui.is_rect_visible(bubble_rect) {
                                        if m.has_preview
                                            && !self.media_textures.contains_key(&m.id)
                                            && self.requested_media.insert(m.id)
                                        {
                                            let _ = self.cmd_tx.send(TgCmd::LoadMediaPreview {
                                                peer_ref: dialog.peer_ref,
                                                peer_id: dialog.peer_id,
                                                msg_id: m.id,
                                                kind: m.media_kind,
                                            });
                                        }
                                        if !m.outgoing
                                            && let Some(spid) = m.sender_peer_id
                                            && !self.avatar_textures.contains_key(&spid)
                                            && !self.requested_avatars.contains(&spid)
                                        {
                                            sender_avatars_to_fetch.push(spid);
                                        }
                                    }

                                    // Layer-independent hover tracking so Order::Foreground bar never vanishes under cursor
                                    if let Some(ptr) = pointer_pos {
                                        let in_bubble = bubble_rect
                                            .expand2(Vec2::new(8.0, 2.0))
                                            .contains(ptr);
                                        if self.hovered_msg_id == Some(m.id) {
                                            let in_bar_or_bridge = self.hover_bar_rect.is_some_and(|br| {
                                                let bridge = bubble_rect.union(br).expand(10.0);
                                                br.expand(10.0).contains(ptr) || bridge.contains(ptr)
                                            });
                                            if in_bar_or_bridge || in_bubble {
                                                locked_hover_target = Some((bubble_rect, m.clone()));
                                            }
                                        }
                                        if !pointer_on_bar && in_bubble {
                                            hovered_target = Some((bubble_rect, m.clone()));
                                        }
                                    }

                                    ui.add_space(if grouped_with_next { 3.0 } else { 10.0 });
                                }

                                if self.scroll_to_bottom {
                                    ui.scroll_to_cursor(Some(egui::Align::BOTTOM));
                                    self.scroll_to_bottom = false;
                                }
                            });

                        scroll_area_rect = scroll_out.inner_rect;
                        let max_scroll =
                            (scroll_out.content_size.y - scroll_out.inner_rect.height()).max(0.0);
                        self.scrolled_up = max_scroll > 40.0
                            && (max_scroll - scroll_out.state.clamped_offset().y) > 80.0;

                        // Auto-load older messages when scrolled near top
                        if scroll_out.state.clamped_offset().y < 36.0
                            && max_scroll > 20.0
                            && self.chat_search_results.is_none()
                            && !self.loading_older.contains(&active_peer)
                            && !self.reached_top.contains(&active_peer)
                            && !msgs.is_empty()
                        {
                            trigger_load_older = true;
                        }
                    });

                for pid in sender_avatars_to_fetch {
                    self.request_avatar_if_needed(None, pid);
                }

                if trigger_load_older
                    && let Some(first) = msgs.first()
                {
                    self.loading_older.insert(active_peer);
                    let _ = self.cmd_tx.send(TgCmd::LoadOlder {
                        peer_ref: dialog.peer_ref,
                        peer_id: dialog.peer_id,
                        offset_id: first.id,
                    });
                }

                // Floating non-shifting hover action bar for AT MOST ONE message (layer-safe, side-anchored!)
                let active_hover = locked_hover_target.or(hovered_target);
                if let Some((rect, m)) = active_hover {
                    self.hovered_msg_id = Some(m.id);
                    let est_w = self
                        .hover_bar_rect
                        .map(|r| r.width())
                        .unwrap_or(if m.outgoing { 286.0 } else { 256.0 });
                    let clamp_y = |y: f32| {
                        let max_y = (scroll_area_rect.bottom() - 34.0)
                            .max(scroll_area_rect.top() + 2.0);
                        y.clamp(scroll_area_rect.top() + 2.0, max_y)
                    };
                    let bar_pos = if !m.outgoing
                        && rect.right() + 6.0 + est_w <= scroll_area_rect.right()
                    {
                        // Incoming: right beside the bubble
                        egui::Pos2::new(rect.right() + 6.0, clamp_y(rect.top()))
                    } else if m.outgoing
                        && rect.left() - 6.0 - est_w >= scroll_area_rect.left()
                    {
                        // Outgoing: left beside the bubble
                        egui::Pos2::new(rect.left() - 6.0 - est_w, clamp_y(rect.top()))
                    } else {
                        // Wide bubble fallback: neatly aligned at top edge inside viewport
                        let x = if m.outgoing {
                            (rect.right() - est_w).max(scroll_area_rect.left() + 4.0)
                        } else {
                            rect.left()
                                .min((scroll_area_rect.right() - est_w - 4.0).max(scroll_area_rect.left() + 4.0))
                        };
                        egui::Pos2::new(x, clamp_y(rect.top() - 30.0))
                    };
                    let area_resp = egui::Area::new(egui::Id::unique("msg_hover_overlay"))
                        .order(egui::Order::Foreground)
                        .fixed_pos(bar_pos)
                        .show(&ctx, |ui| {
                            egui::Frame::new()
                                .fill(scheme.surface_container_high)
                                .stroke(Stroke::new(1.0, scheme.outline_variant))
                                .corner_radius(CornerRadius::same(16))
                                .shadow(floating_shadow(scheme.dark))
                                .inner_margin(Margin::symmetric(6, 3))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 3.0;
                                        let pill = |ui: &mut egui::Ui, lbl: &str| {
                                            ui.add(
                                                egui::Button::new(
                                                    RichText::new(lbl)
                                                        .size(11.5)
                                                        .color(scheme.on_surface),
                                                )
                                                .fill(Color32::TRANSPARENT)
                                                .corner_radius(CornerRadius::same(10)),
                                            )
                                        };
                                        if pill(ui, "Reply").clicked() {
                                            let preview = if m.text.is_empty() {
                                                m.media_label.clone().unwrap_or_else(|| "media".to_string())
                                            } else {
                                                truncate(&m.text, 40)
                                            };
                                            action_reply = Some((m.id, format!("{}: {preview}", m.sender)));
                                        }
                                        if icons::icon_button(
                                            ui,
                                            24.0,
                                            12,
                                            "Like",
                                            Color32::TRANSPARENT,
                                            state_layer(scheme.surface_container_high, scheme.on_surface, 0.10),
                                            scheme.primary,
                                            icons::draw_thumb_up,
                                        )
                                        .clicked()
                                        {
                                            let already = m.reactions.iter().any(|r| r.emoji == "👍" && r.chosen);
                                            action_react = Some((m.id, "👍".to_string(), already));
                                        }
                                        if icons::icon_button(
                                            ui,
                                            24.0,
                                            12,
                                            "Love",
                                            Color32::TRANSPARENT,
                                            state_layer(scheme.surface_container_high, scheme.on_surface, 0.10),
                                            scheme.error,
                                            icons::draw_heart,
                                        )
                                        .clicked()
                                        {
                                            let already = m.reactions.iter().any(|r| r.emoji == "❤️" && r.chosen);
                                            action_react = Some((m.id, "❤️".to_string(), already));
                                        }
                                        if icons::icon_button(
                                            ui,
                                            24.0,
                                            12,
                                            "Fire",
                                            Color32::TRANSPARENT,
                                            state_layer(scheme.surface_container_high, scheme.on_surface, 0.10),
                                            scheme.tertiary,
                                            icons::draw_star,
                                        )
                                        .clicked()
                                        {
                                            let already = m.reactions.iter().any(|r| r.emoji == "🔥" && r.chosen);
                                            action_react = Some((m.id, "🔥".to_string(), already));
                                        }
                                        if pill(ui, "Fwd").clicked() {
                                            action_forward = Some(m.id);
                                        }
                                        if m.outgoing && pill(ui, "Edit").clicked() {
                                            action_edit = Some((m.id, m.text.clone()));
                                        }
                                        if pill(ui, "Pin").clicked() {
                                            action_pin = Some(m.id);
                                        }
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("Del")
                                                        .size(11.5)
                                                        .color(scheme.error),
                                                )
                                                .fill(Color32::TRANSPARENT)
                                                .corner_radius(CornerRadius::same(10)),
                                            )
                                            .clicked()
                                        {
                                            action_delete = Some(m.id);
                                        }
                                    });
                                });
                        });
                    self.hover_bar_rect = Some(area_resp.response.rect);
                } else {
                    self.hovered_msg_id = None;
                    self.hover_bar_rect = None;
                }

                // Floating Scroll-to-Bottom FAB (M3 Expressive tertiary_container + ambient shadow)
                if self.scrolled_up && scroll_area_rect.width() > 100.0 {
                    let fab_pos = egui::Pos2::new(
                        scroll_area_rect.right() - 52.0,
                        scroll_area_rect.bottom() - 52.0,
                    );
                    egui::Area::new(egui::Id::unique("scroll_bottom_fab"))
                        .order(egui::Order::Foreground)
                        .fixed_pos(fab_pos)
                        .show(&ctx, |ui| {
                            egui::Frame::new()
                                .corner_radius(CornerRadius::same(16))
                                .shadow(floating_shadow(scheme.dark))
                                .show(ui, |ui| {
                                    if icons::icon_button(
                                        ui,
                                        42.0,
                                        16,
                                        "Scroll to bottom",
                                        scheme.tertiary_container,
                                        state_layer(
                                            scheme.tertiary_container,
                                            scheme.on_tertiary_container,
                                            0.10,
                                        ),
                                        scheme.on_tertiary_container,
                                        icons::draw_arrow_down,
                                    )
                                    .clicked()
                                    {
                                        self.scrolled_up = false;
                                        self.scroll_to_bottom = true;
                                    }
                                });
                        });
                }

                if let Some((msg_id, preview)) = action_reply {
                    self.compose_mode = ComposeMode::Reply { msg_id, preview };
                }
                if let Some((msg_id, text)) = action_edit {
                    self.compose_mode = ComposeMode::Edit { msg_id };
                    self.input_text = text;
                }
                if let Some(msg_id) = action_delete {
                    let _ = self.cmd_tx.send(TgCmd::DeleteMessage {
                        peer_ref: dialog.peer_ref,
                        peer_id: dialog.peer_id,
                        msg_id,
                    });
                }
                if let Some((msg_id, play_audio)) = action_open_media {
                    let _ = self.cmd_tx.send(TgCmd::DownloadAndOpenMedia {
                        peer_ref: dialog.peer_ref,
                        peer_id: dialog.peer_id,
                        msg_id,
                        play_audio,
                    });
                }
                if let Some(msg_id) = action_lightbox {
                    self.lightbox_msg_id = Some(msg_id);
                }
                if let Some((msg_id, emoji, remove)) = action_react {
                    let _ = self.cmd_tx.send(TgCmd::ReactMessage {
                        peer_ref: dialog.peer_ref,
                        peer_id: dialog.peer_id,
                        msg_id,
                        emoji,
                        remove,
                    });
                }
                if let Some(msg_id) = action_forward {
                    self.forward_modal = Some((dialog.peer_ref, msg_id));
                }
                if let Some(msg_id) = action_pin {
                    let _ = self.cmd_tx.send(TgCmd::PinMessage {
                        peer_ref: dialog.peer_ref,
                        msg_id,
                    });
                }

                // Bottom Floating Pill Composer + Attach File + Morphing Send FAB
                egui::Frame::new()
                    .inner_margin(Margin::symmetric(16, 8))
                    .show(ui, |ui| {
                        if self.compose_mode != ComposeMode::New {
                            egui::Frame::new()
                                .fill(scheme.tertiary_container)
                                .corner_radius(CornerRadius::same(12))
                                .inner_margin(Margin::symmetric(12, 5))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        let bar = ui.allocate_space(Vec2::new(3.0, 16.0)).1;
                                        ui.painter().rect_filled(
                                            bar,
                                            CornerRadius::same(2),
                                            scheme.tertiary,
                                        );
                                        let banner = match &self.compose_mode {
                                            ComposeMode::Reply { preview, .. } => {
                                                format!("Replying to {preview}")
                                            }
                                            ComposeMode::Edit { msg_id } => {
                                                format!("Editing message #{msg_id}")
                                            }
                                            ComposeMode::New => String::new(),
                                        };
                                        ui.label(
                                            RichText::new(banner)
                                                .size(12.5)
                                                .color(scheme.on_tertiary_container),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if icons::icon_button(
                                                    ui,
                                                    20.0,
                                                    10,
                                                    "Cancel (Esc)",
                                                    Color32::TRANSPARENT,
                                                    scheme.surface_container_highest,
                                                    scheme.on_tertiary_container,
                                                    icons::draw_close,
                                                )
                                                .clicked()
                                                {
                                                    self.compose_mode = ComposeMode::New;
                                                    self.input_text.clear();
                                                }
                                            },
                                        );
                                    });
                                });
                            ui.add_space(6.0);
                        }

                        let mut should_send = false;
                        ui.horizontal(|ui| {
                            // Attach file / photo button
                            if icons::icon_button(
                                ui,
                                42.0,
                                21,
                                "Attach photo or file",
                                scheme.surface_container_high,
                                scheme.surface_container_highest,
                                scheme.on_surface_variant,
                                icons::draw_clip,
                            )
                            .clicked()
                            {
                                self.spawn_file_picker(ctx.clone());
                            }

                            ui.add_space(6.0);

                            egui::Frame::new()
                                .fill(scheme.surface_container_high)
                                .corner_radius(CornerRadius::same(26))
                                .shadow(floating_shadow(scheme.dark))
                                .inner_margin(Margin::symmetric(18, 11))
                                .show(ui, |ui| {
                                    let enter_no_shift = ui.input(|i| {
                                        i.key_pressed(egui::Key::Enter) && !i.modifiers.shift
                                    });
                                    let resp = ui.add(
                                        egui::TextEdit::multiline(&mut self.input_text)
                                            .frame(egui::Frame::NONE)
                                            .desired_rows(1)
                                            .desired_width((ui.available_width() - 62.0).max(160.0))
                                            .hint_text("Message..."),
                                    );
                                    if resp.has_focus() && enter_no_shift {
                                        should_send = true;
                                    }
                                });

                            ui.add_space(6.0);

                            let has_text = !self.input_text.trim().is_empty();
                            let raw_t = ctx.animate_bool_with_time(
                                ui.make_persistent_id("send_fab_morph"),
                                has_text,
                                0.20,
                            );
                            let active_t = emphasized_ease(raw_t);
                            let fab_r = (21.0 - 7.0 * active_t).round() as u8;
                            let fab_bg = lerp_color(
                                scheme.surface_container_high,
                                scheme.primary,
                                active_t,
                            );
                            let fab_fg = lerp_color(
                                scheme.on_surface_variant,
                                scheme.on_primary,
                                active_t,
                            );
                            if icons::icon_button(
                                ui,
                                42.0,
                                fab_r,
                                "Send (Enter)",
                                fab_bg,
                                if has_text {
                                    state_layer(scheme.primary, scheme.on_primary, 0.10)
                                } else {
                                    state_layer(scheme.surface_container_high, scheme.on_surface, 0.08)
                                },
                                fab_fg,
                                icons::draw_send,
                            )
                            .clicked()
                                && has_text
                            {
                                should_send = true;
                            }
                        });

                        if should_send {
                            self.send_current_input();
                        }
                    });
            });

        self.render_forward_modal(&ctx, &scheme);
        self.render_lightbox(&ctx, &scheme);
        self.render_theme_sheet(&ctx, &scheme);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        let _ = self.cmd_tx.send(TgCmd::Shutdown);
    }
}

fn m3_primary_button(ui: &mut egui::Ui, label: &str, scheme: &M3Scheme) -> egui::Response {
    ui.add(
        egui::Button::new(
            RichText::new(label)
                .size(14.0)
                .strong()
                .color(scheme.on_primary),
        )
        .fill(scheme.primary)
        .corner_radius(CornerRadius::same(20))
        .min_size(Vec2::new(140.0, 38.0)),
    )
}

fn date_label(ts: i64) -> String {
    let Some(dt) = DateTime::from_timestamp(ts, 0) else {
        return "Unknown".to_string();
    };
    let local = dt.with_timezone(&Local).date_naive();
    let today = Local::now().date_naive();
    let diff = (today - local).num_days();
    if diff == 0 {
        "Today".to_string()
    } else if diff == 1 {
        "Yesterday".to_string()
    } else {
        local.format("%d %b %Y").to_string()
    }
}

fn truncate(s: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let mut chars = s.chars();
    let out: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() && max_chars > 1 {
        let mut trimmed: String = out.chars().take(max_chars - 1).collect();
        trimmed.push('…');
        trimmed
    } else {
        out
    }
}
