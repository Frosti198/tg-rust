use std::collections::{HashMap, HashSet, VecDeque};

use chrono::{DateTime, Local};
use eframe::egui::{self, Color32, CornerRadius, Margin, RichText, Sense, Stroke, Vec2};
use grammers_session::types::PeerId;
use tokio::sync::mpsc;

use crate::icons;
use crate::tg::{ChatKind, ChatMessage, DialogItem, TgCmd, TgEvent};
use crate::theme::{
    M3Scheme, SeedTheme, draw_ambient_glow, floating_shadow, lerp_color, load_system_fonts,
};

const MAX_CACHED_MESSAGES: usize = 200;
const MAX_TEXTURES: usize = 64;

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
    dark_mode: bool,
    theme_dirty: bool,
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

    compose_mode: ComposeMode,
    input_text: String,
    status: String,
    scroll_to_bottom: bool,

    // Photo preview GPU cache + lightbox
    textures: HashMap<i32, egui::TextureHandle>,
    texture_order: VecDeque<i32>,
    requested_photos: HashSet<i32>,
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
        let seed = SeedTheme::Blue;
        let dark_mode = true;
        M3Scheme::from_seed(seed, dark_mode).apply_to_egui(&cc.egui_ctx);

        Self {
            cmd_tx,
            evt_rx,
            seed,
            dark_mode,
            theme_dirty: false,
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
            compose_mode: ComposeMode::New,
            input_text: String::new(),
            status: "Connecting to Telegram...".to_string(),
            scroll_to_bottom: false,
            textures: HashMap::new(),
            texture_order: VecDeque::new(),
            requested_photos: HashSet::new(),
            lightbox_msg_id: None,
        }
    }

    fn drain_events(&mut self, ctx: &egui::Context) {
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
                    }
                    self.dialogs = d;
                }
                TgEvent::HistoryLoaded {
                    peer_id,
                    messages,
                    prepend,
                } => {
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
                        *entry = messages;
                        self.scroll_to_bottom = true;
                        if let Some(d) = self.dialogs.iter_mut().find(|d| d.peer_id == peer_id) {
                            d.unread = 0;
                        }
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
                TgEvent::PhotoLoaded {
                    msg_id,
                    width,
                    height,
                    rgba,
                } => {
                    let img = egui::ColorImage::from_rgba_unmultiplied([width, height], &rgba);
                    let handle =
                        ctx.load_texture(format!("photo_{msg_id}"), img, egui::TextureOptions::LINEAR);
                    self.textures.insert(msg_id, handle);
                    self.texture_order.push_back(msg_id);
                    while self.texture_order.len() > MAX_TEXTURES {
                        if let Some(old_id) = self.texture_order.pop_front() {
                            self.textures.remove(&old_id);
                            self.requested_photos.remove(&old_id);
                        }
                    }
                }
                TgEvent::Status(s) => self.status = s,
                TgEvent::Error(e) => self.status = format!("Error: {e}"),
            }
        }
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
                        .inner_margin(Margin::same(32))
                        .show(ui, |ui| {
                            ui.set_max_width(360.0);
                            ui.horizontal(|ui| {
                                icons::draw_avatar(ui, 44.0, "TG", 0, scheme);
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
        let Some(active_peer) = self.active_peer else {
            return;
        };
        let Some(dialog) = self.dialogs.iter().find(|d| d.peer_id == active_peer) else {
            return;
        };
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

    fn render_lightbox(&mut self, ctx: &egui::Context, scheme: &M3Scheme) {
        let Some(msg_id) = self.lightbox_msg_id else {
            return;
        };
        let Some(tex) = self.textures.get(&msg_id).cloned() else {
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
                let scrim = ui.allocate_rect(screen, Sense::click());
                ui.painter()
                    .rect_filled(screen, CornerRadius::ZERO, Color32::from_black_alpha(190));
                if scrim.clicked() {
                    close = true;
                }

                let card_w = (screen.width() * 0.82).min(780.0);
                let card_h = (screen.height() * 0.82).min(640.0);
                let card_rect = egui::Rect::from_center_size(screen.center(), Vec2::new(card_w, card_h));

                ui.scope_builder(egui::UiBuilder::new().max_rect(card_rect), |ui| {
                    egui::Frame::new()
                        .fill(scheme.surface_container)
                        .corner_radius(CornerRadius::same(24))
                        .inner_margin(Margin::same(16))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("Photo #{msg_id}"))
                                        .size(15.0)
                                        .strong()
                                        .color(scheme.on_surface),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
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
                                    },
                                );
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
                msg_id,
            });
        }
        if close {
            self.lightbox_msg_id = None;
        }
    }
}

impl eframe::App for TgGuiApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.drain_events(&ctx);

        // Global keyboard shortcuts
        if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::K)) {
            self.focus_search = true;
        }
        if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::L)) {
            self.dark_mode = !self.dark_mode;
            self.theme_dirty = true;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.lightbox_msg_id.is_some() {
                self.lightbox_msg_id = None;
            } else if self.compose_mode != ComposeMode::New {
                self.compose_mode = ComposeMode::New;
                self.input_text.clear();
            } else if !self.search.is_empty() {
                self.search.clear();
            }
        }

        let scheme = M3Scheme::from_seed(self.seed, self.dark_mode);
        if self.theme_dirty {
            scheme.apply_to_egui(&ctx);
            self.theme_dirty = false;
        }

        if self.auth_screen != AuthScreen::Ready {
            self.render_auth_screen(ui, &scheme);
            return;
        }

        // Left Material You Floating Sidebar Card (Mochy Expressive)
        egui::Panel::left("dialogs_panel")
            .default_size(324.0)
            .min_size(260.0)
            .max_size(430.0)
            .frame(
                egui::Frame::new()
                    .fill(scheme.surface)
                    .inner_margin(Margin {
                        left: 12,
                        right: 6,
                        top: 12,
                        bottom: 12,
                    }),
            )
            .show(ui, |ui| {
                egui::Frame::new()
                    .fill(scheme.surface_container_low)
                    .corner_radius(CornerRadius::same(22))
                    .shadow(floating_shadow(scheme.dark))
                    .inner_margin(Margin::symmetric(12, 12))
                    .show(ui, |ui| {
                        ui.set_min_height(ui.available_height());
                // Top bar: brand + action icon buttons (Palette / Theme / Refresh)
                ui.horizontal(|ui| {
                    let dot_rect = ui.allocate_space(Vec2::splat(10.0)).1;
                    ui.painter()
                        .circle_filled(dot_rect.center(), 4.5, scheme.online);
                    ui.label(
                        RichText::new("Telegram")
                            .size(18.0)
                            .strong()
                            .color(scheme.on_surface),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icons::icon_button(
                            ui,
                            32.0,
                            16,
                            "Refresh chats",
                            Color32::TRANSPARENT,
                            scheme.surface_container_high,
                            scheme.on_surface_variant,
                            icons::draw_refresh,
                        )
                        .clicked()
                        {
                            let _ = self.cmd_tx.send(TgCmd::LoadDialogs);
                        }
                        if icons::icon_button(
                            ui,
                            32.0,
                            16,
                            "Toggle Dark / Light (Ctrl+L)",
                            Color32::TRANSPARENT,
                            scheme.surface_container_high,
                            scheme.on_surface_variant,
                            if self.dark_mode {
                                icons::draw_sun
                            } else {
                                icons::draw_moon
                            },
                        )
                        .clicked()
                        {
                            self.dark_mode = !self.dark_mode;
                            self.theme_dirty = true;
                        }
                        if icons::icon_button(
                            ui,
                            32.0,
                            16,
                            &format!("Material You Color: {}", self.seed.label()),
                            Color32::TRANSPARENT,
                            scheme.surface_container_high,
                            self.seed.swatch(),
                            icons::draw_palette_dot,
                        )
                        .clicked()
                        {
                            self.seed = self.seed.next();
                            self.theme_dirty = true;
                        }
                    });
                });

                ui.add_space(10.0);

                // M3 Pill Search Bar
                egui::Frame::new()
                    .fill(scheme.surface_container_high)
                    .corner_radius(CornerRadius::same(20))
                    .inner_margin(Margin::symmetric(12, 6))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let icon_rect = ui.allocate_space(Vec2::splat(18.0)).1;
                            icons::draw_search(ui.painter(), icon_rect, scheme.on_surface_variant);
                            let resp = ui.add(
                                egui::TextEdit::singleline(&mut self.search)
                                    .frame(egui::Frame::NONE)
                                    .hint_text("Search (Ctrl+K)")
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
                                    scheme.surface_container_highest,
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

                // M3 Filter Chips
                let unread_total = self.dialogs.iter().filter(|d| d.unread > 0).count();
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for (tab, label) in [
                        (ChatFilter::All, "All".to_string()),
                        (
                            ChatFilter::Unread,
                            if unread_total > 0 {
                                format!("Unread ({unread_total})")
                            } else {
                                "Unread".to_string()
                            },
                        ),
                        (ChatFilter::Groups, "Groups".to_string()),
                        (ChatFilter::Channels, "Channels".to_string()),
                    ] {
                        let active = self.filter == tab;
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
                        let stroke = if active {
                            Stroke::NONE
                        } else {
                            Stroke::new(1.0, scheme.outline_variant)
                        };
                        if ui
                            .add(
                                egui::Button::new(RichText::new(label).size(12.0).color(fg))
                                    .fill(fill)
                                    .stroke(stroke)
                                    .corner_radius(CornerRadius::same(10)),
                            )
                            .clicked()
                        {
                            self.filter = tab;
                        }
                    }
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
                            let sel_t = ctx.animate_bool_with_time(
                                ui.make_persistent_id(("dialog_sel", d.peer_id)),
                                selected,
                                0.18,
                            );
                            let card_r = (14.0 + 8.0 * sel_t).round() as u8;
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

                            let resp = egui::Frame::new()
                                .fill(bg)
                                .corner_radius(CornerRadius::same(card_r))
                                .inner_margin(Margin::symmetric(10, 8))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        let seed = d.peer_id.bare_id().unwrap_or(0) as u64;
                                        icons::draw_avatar(ui, 42.0, &d.title, seed, &scheme);
                                        ui.add_space(6.0);
                                        ui.vertical(|ui| {
                                            ui.horizontal(|ui| {
                                                let pin_prefix = if d.pinned { "• " } else { "" };
                                                ui.label(
                                                    RichText::new(format!(
                                                        "{pin_prefix}{}",
                                                        truncate(&d.title, 20)
                                                    ))
                                                    .size(14.0)
                                                    .strong()
                                                    .color(title_fg),
                                                );
                                                ui.with_layout(
                                                    egui::Layout::right_to_left(egui::Align::Center),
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
                                                                .corner_radius(CornerRadius::same(10))
                                                                .inner_margin(Margin::symmetric(7, 1))
                                                                .show(ui, |ui| {
                                                                    ui.label(
                                                                        RichText::new(
                                                                            d.unread.to_string(),
                                                                        )
                                                                        .size(11.0)
                                                                        .strong()
                                                                        .color(scheme.on_primary),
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

                            if !selected && resp.hovered() {
                                ui.painter().rect_filled(
                                    resp.rect,
                                    CornerRadius::same(16),
                                    scheme.surface_container_high.gamma_multiply(0.45),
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
                    self.status = format!("Opened {title}");
                    let _ = self.cmd_tx.send(TgCmd::OpenChat { peer_ref, peer_id });
                }
                    });
            });

        // Right Main Chat Surface with Mochy Ambient GPU Glow
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(scheme.surface))
            .show(ui, |ui| {
                // Draw subtle dynamic ambient gradient behind entire chat pane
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

                // Floating Pill Top Chat Header (Mochy Expressive)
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
                            icons::draw_avatar(ui, 36.0, &dialog.title, seed, &scheme);
                            ui.add_space(6.0);
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new(&dialog.title)
                                        .size(16.0)
                                        .strong()
                                        .color(scheme.on_surface),
                                );
                                let subtitle = if self.is_demo {
                                    "Demo · Dynamic Material You"
                                } else {
                                    match dialog.kind {
                                        ChatKind::User => "Direct message",
                                        ChatKind::Group => "Group chat",
                                        ChatKind::Channel => "Channel",
                                    }
                                };
                                ui.label(
                                    RichText::new(subtitle)
                                        .size(12.0)
                                        .color(scheme.on_surface_variant),
                                );
                            });

                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("Load older")
                                                .size(12.5)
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
                            });
                    });

                let compose_h = if self.compose_mode != ComposeMode::New {
                    112.0
                } else {
                    82.0
                };
                let scroll_h = (ui.available_height() - compose_h).max(120.0);

                let msgs = self.messages.get(&active_peer).cloned().unwrap_or_default();
                let mut action_reply = None;
                let mut action_edit = None;
                let mut action_delete = None;
                let mut action_open_media = None;
                let mut action_lightbox = None;

                egui::Frame::new()
                    .inner_margin(Margin::symmetric(18, 8))
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt(("msgs_scroll", active_peer))
                            .max_height(scroll_h)
                            .auto_shrink([false, false])
                            .stick_to_bottom(true)
                            .show(ui, |ui| {
                                if self.scroll_to_bottom {
                                    ui.scroll_to_cursor(Some(egui::Align::BOTTOM));
                                    self.scroll_to_bottom = false;
                                }

                                let mut prev_day: Option<String> = None;

                                for (idx, m) in msgs.iter().enumerate() {
                                    // Date divider pill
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

                                    // Grouping logic: same sender within 3 min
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

                                    // Lazy-load inline photos
                                    if m.is_photo
                                        && !self.textures.contains_key(&m.id)
                                        && self.requested_photos.insert(m.id)
                                    {
                                        let _ = self.cmd_tx.send(TgCmd::LoadPhotoPreview {
                                            peer_ref: dialog.peer_ref,
                                            msg_id: m.id,
                                        });
                                    }

                                    // Asymmetric Material You bubble corners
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

                                    let align = if m.outgoing {
                                        egui::Align::Max
                                    } else {
                                        egui::Align::Min
                                    };

                                    ui.with_layout(egui::Layout::top_down(align), |ui| {
                                        let bubble_bg = if m.outgoing {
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
                                        let max_w =
                                            (ui.available_width() * 0.68).clamp(240.0, 580.0);

                                        let frame_resp = egui::Frame::new()
                                            .fill(bubble_bg)
                                            .corner_radius(rounding)
                                            .inner_margin(Margin::symmetric(14, 9))
                                            .show(ui, |ui| {
                                                ui.set_max_width(max_w);

                                                // Sender name (only on first message in group & incoming)
                                                if !m.outgoing && !grouped_with_prev {
                                                    ui.label(
                                                        RichText::new(&m.sender)
                                                            .size(12.5)
                                                            .strong()
                                                            .color(scheme.sender_color(
                                                                m.sender_color_seed,
                                                            )),
                                                    );
                                                }

                                                // Reply quote block
                                                if let Some(rid) = m.reply_to_id {
                                                    let quote = msgs
                                                        .iter()
                                                        .find(|x| x.id == rid)
                                                        .map(|x| {
                                                            format!(
                                                                "{}: {}",
                                                                x.sender,
                                                                truncate(&x.text, 55)
                                                            )
                                                        })
                                                        .unwrap_or_else(|| format!("msg #{rid}"));
                                                    egui::Frame::new()
                                                        .fill(scheme.tertiary_container)
                                                        .corner_radius(CornerRadius::same(10))
                                                        .inner_margin(Margin::symmetric(8, 4))
                                                        .show(ui, |ui| {
                                                            ui.label(
                                                                RichText::new(quote)
                                                                    .size(12.0)
                                                                    .color(
                                                                        scheme
                                                                            .on_tertiary_container,
                                                                    ),
                                                            );
                                                        });
                                                    ui.add_space(4.0);
                                                }

                                                // Inline photo preview
                                                if let Some(tex) = self.textures.get(&m.id) {
                                                    let sz = tex.resolution_vec2();
                                                    let scale =
                                                        (320.0 / sz.x).min(260.0 / sz.y).min(1.0);
                                                    let img_resp = ui
                                                        .add(
                                                            egui::Image::new((
                                                                tex.id(),
                                                                sz * scale,
                                                            ))
                                                            .corner_radius(CornerRadius::same(12))
                                                            .sense(Sense::click()),
                                                        )
                                                        .on_hover_text("Click to preview");
                                                    if img_resp.clicked() {
                                                        action_lightbox = Some(m.id);
                                                    }
                                                } else if let Some(ref media) = m.media_label {
                                                    if m.has_downloadable_media {
                                                        let btn = egui::Frame::new()
                                                            .fill(scheme.secondary_container)
                                                            .corner_radius(CornerRadius::same(12))
                                                            .inner_margin(Margin::symmetric(10, 6))
                                                            .show(ui, |ui| {
                                                                ui.horizontal(|ui| {
                                                                    let ir = ui
                                                                        .allocate_space(
                                                                            Vec2::splat(16.0),
                                                                        )
                                                                        .1;
                                                                    icons::draw_clip(
                                                                        ui.painter(),
                                                                        ir,
                                                                        scheme
                                                                            .on_secondary_container,
                                                                    );
                                                                    ui.label(
                                                                        RichText::new(media)
                                                                            .size(13.0)
                                                                            .color(
                                                                                scheme
                                                                                    .on_secondary_container,
                                                                            ),
                                                                    );
                                                                });
                                                            })
                                                            .response
                                                            .interact(Sense::click());
                                                        if btn.clicked() {
                                                            action_open_media = Some(m.id);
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

                                                // Subtle timestamp footer
                                                ui.with_layout(
                                                    egui::Layout::right_to_left(
                                                        egui::Align::Center,
                                                    ),
                                                    |ui| {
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
                                                    },
                                                );
                                            })
                                            .response;

                                        frame_resp.context_menu(|ui| {
                                            if ui.button("Reply").clicked() {
                                                let preview = if m.text.is_empty() {
                                                    m.media_label
                                                        .clone()
                                                        .unwrap_or_else(|| "media".to_string())
                                                } else {
                                                    truncate(&m.text, 40)
                                                };
                                                action_reply =
                                                    Some((m.id, format!("{}: {preview}", m.sender)));
                                                ui.close();
                                            }
                                            if m.outgoing && ui.button("Edit").clicked() {
                                                action_edit = Some((m.id, m.text.clone()));
                                                ui.close();
                                            }
                                            if ui.button("Copy text").clicked() {
                                                ctx.copy_text(m.text.clone());
                                                ui.close();
                                            }
                                            if m.has_downloadable_media
                                                && ui.button("Open media").clicked()
                                            {
                                                action_open_media = Some(m.id);
                                                ui.close();
                                            }
                                            if ui
                                                .button(
                                                    RichText::new("Delete").color(scheme.error),
                                                )
                                                .clicked()
                                            {
                                                action_delete = Some(m.id);
                                                ui.close();
                                            }
                                        });
                                    });

                                    ui.add_space(if grouped_with_next { 3.0 } else { 10.0 });
                                }
                            });
                    });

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
                if let Some(msg_id) = action_open_media {
                    let _ = self.cmd_tx.send(TgCmd::DownloadAndOpenMedia {
                        peer_ref: dialog.peer_ref,
                        msg_id,
                    });
                }
                if let Some(msg_id) = action_lightbox {
                    self.lightbox_msg_id = Some(msg_id);
                }

                // Bottom Material You Expressive Composer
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
                            // Floating Pill input container with soft elevation shadow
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
                                            .desired_width((ui.available_width() - 60.0).max(160.0))
                                            .hint_text("Message..."),
                                    );
                                    if resp.has_focus() && enter_no_shift {
                                        should_send = true;
                                    }
                                });

                            ui.add_space(8.0);

                            // M3 Expressive Morphing FAB Send button (circle r=20 -> squircle r=13 over 180ms)
                            let has_text = !self.input_text.trim().is_empty();
                            let active_t = ctx.animate_bool_with_time(
                                ui.make_persistent_id("send_fab_morph"),
                                has_text,
                                0.18,
                            );
                            let fab_r = (20.0 - 7.0 * active_t).round() as u8;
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
                                    scheme.primary.gamma_multiply(1.08)
                                } else {
                                    scheme.surface_container_highest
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

        self.render_lightbox(&ctx, &scheme);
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
