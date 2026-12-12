use std::collections::HashMap;
use std::time::Duration;

use chrono::Local;
use eframe::egui;
use grammers_session::types::{PeerAuth, PeerId, PeerRef};
use tokio::sync::mpsc;

use crate::icons::circular_avatar_rgba;
use crate::tg::{
    ChatKind, ChatMessage, DialogItem, MediaKind, PeerProfileInfo, ReactionItem, TgCmd, TgEvent,
    format_time,
};

fn demo_peer_ref(id: PeerId) -> PeerRef {
    PeerRef {
        id,
        auth: PeerAuth::default(),
    }
}

fn emit(evt_tx: &mpsc::UnboundedSender<TgEvent>, ctx: &egui::Context, evt: TgEvent) {
    let _ = evt_tx.send(evt);
    ctx.request_repaint();
}

fn generate_demo_photo(variant: u8) -> (usize, usize, Vec<u8>) {
    let (w, h) = (320usize, 200usize);
    let mut rgba = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        let fy = y as f32 / (h - 1) as f32;
        for x in 0..w {
            let fx = x as f32 / (w - 1) as f32;
            let dx = fx - 0.65;
            let dy = fy - 0.35;
            let glow = (1.0 - (dx * dx + dy * dy).sqrt() * 1.45).clamp(0.0, 1.0);
            let wave = ((fx * 6.0 + fy * 2.5).sin() * 0.5 + 0.5) * 0.25;

            let (r, g, b) = if variant == 0 {
                let r = (28.0 + fx * 65.0 + glow * 130.0 + wave * 40.0).min(255.0) as u8;
                let g = (34.0 + fy * 55.0 + glow * 115.0 + wave * 35.0).min(255.0) as u8;
                let b = (78.0 + (1.0 - fy) * 110.0 + glow * 90.0).min(255.0) as u8;
                (r, g, b)
            } else {
                let r = (45.0 + (1.0 - fx) * 135.0 + glow * 95.0).min(255.0) as u8;
                let g = (40.0 + fy * 95.0 + glow * 85.0 + wave * 30.0).min(255.0) as u8;
                let b = (58.0 + fx * 85.0 + wave * 45.0).min(255.0) as u8;
                (r, g, b)
            };
            rgba.extend_from_slice(&[r, g, b, 255]);
        }
    }
    (w, h, rgba)
}

fn generate_demo_avatar(seed: u64) -> (usize, usize, Vec<u8>) {
    let (w, h) = (96u32, 96u32);
    let mut buf = image::RgbaImage::new(w, h);
    let hue = (seed % 6) as f32;
    for y in 0..h {
        let fy = y as f32 / (h - 1) as f32;
        for x in 0..w {
            let fx = x as f32 / (w - 1) as f32;
            let (r, g, b) = match hue as u32 {
                0 => ((45.0 + fx * 90.0) as u8, (90.0 + fy * 110.0) as u8, (200.0 + fx * 45.0) as u8),
                1 => ((110.0 + fx * 95.0) as u8, (65.0 + fy * 90.0) as u8, (215.0 - fy * 40.0) as u8),
                2 => ((45.0 + fy * 80.0) as u8, (140.0 + fx * 75.0) as u8, (105.0 + fy * 60.0) as u8),
                3 => ((205.0 - fy * 40.0) as u8, (95.0 + fx * 85.0) as u8, (75.0 + fy * 55.0) as u8),
                4 => ((195.0 - fx * 30.0) as u8, (75.0 + fy * 85.0) as u8, (130.0 + fx * 85.0) as u8),
                _ => ((55.0 + fx * 85.0) as u8, (135.0 + fy * 80.0) as u8, (175.0 + fx * 55.0) as u8),
            };
            buf.put_pixel(x, y, image::Rgba([r, g, b, 255]));
        }
    }
    circular_avatar_rgba(&image::DynamicImage::ImageRgba8(buf), 96)
}

pub async fn run_demo_worker(
    ctx: egui::Context,
    mut cmd_rx: mpsc::UnboundedReceiver<TgCmd>,
    evt_tx: mpsc::UnboundedSender<TgEvent>,
) {
    let now = Local::now().timestamp();
    let yesterday = now - 86_400;

    let p_aitu = PeerId::chat_unchecked(1001);
    let p_saved = PeerId::user_unchecked(1002);
    let p_design = PeerId::chat_unchecked(1003);
    let p_cachy = PeerId::channel_unchecked(1004);
    let p_alex = PeerId::user_unchecked(1005);
    let p_rust = PeerId::channel_unchecked(1006);

    let dialogs = vec![
        DialogItem {
            peer_id: p_design,
            peer_ref: demo_peer_ref(p_design),
            title: "Material You / Design".to_string(),
            kind: ChatKind::Group,
            username: Some("m3_design_lab".to_string()),
            status_text: "42 members".to_string(),
            is_online: false,
            unread: 2,
            pinned: true,
            preview: "Посмотри как мягко ambient glow перетекает".to_string(),
            time_str: format_time(now - 60),
            last_ts: now - 60,
        },
        DialogItem {
            peer_id: p_saved,
            peer_ref: demo_peer_ref(p_saved),
            title: "Saved Messages".to_string(),
            kind: ChatKind::User,
            username: Some("erolox".to_string()),
            status_text: "online".to_string(),
            is_online: true,
            unread: 0,
            pinned: true,
            preview: "zram-generator: lz4 + zstd(level=6) active".to_string(),
            time_str: format_time(now - 900),
            last_ts: now - 900,
        },
        DialogItem {
            peer_id: p_aitu,
            peer_ref: demo_peer_ref(p_aitu),
            title: "АИТУ Чат · SE-24".to_string(),
            kind: ChatKind::Group,
            username: Some("aitu_se24".to_string()),
            status_text: "128 members".to_string(),
            is_online: false,
            unread: 5,
            pinned: false,
            preview: "Кто уже сдал лабу по сетям?".to_string(),
            time_str: format_time(now - 180),
            last_ts: now - 180,
        },
        DialogItem {
            peer_id: p_alex,
            peer_ref: demo_peer_ref(p_alex),
            title: "Алихан".to_string(),
            kind: ChatKind::User,
            username: Some("alikhan_dev".to_string()),
            status_text: "online".to_string(),
            is_online: true,
            unread: 1,
            pinned: false,
            preview: "Зацени билд на Rust, жрёт 22 МБ вместо 677!".to_string(),
            time_str: format_time(now - 420),
            last_ts: now - 420,
        },
        DialogItem {
            peer_id: p_cachy,
            peer_ref: demo_peer_ref(p_cachy),
            title: "CachyOS & Linux".to_string(),
            kind: ChatKind::Channel,
            username: Some("cachyos_news".to_string()),
            status_text: "18,400 subscribers".to_string(),
            is_online: false,
            unread: 12,
            pinned: false,
            preview: "Kernel 7.3.8-bore + ZRAM multi-comp benchmarks".to_string(),
            time_str: format_time(now - 3600),
            last_ts: now - 3600,
        },
        DialogItem {
            peer_id: p_rust,
            peer_ref: demo_peer_ref(p_rust),
            title: "Rustaceans".to_string(),
            kind: ChatKind::Channel,
            username: Some("rust_lang_news".to_string()),
            status_text: "54,200 subscribers".to_string(),
            is_online: false,
            unread: 0,
            pinned: false,
            preview: "eframe 0.38 native Wayland + grammers 0.12".to_string(),
            time_str: format_time(yesterday),
            last_ts: yesterday,
        },
    ];

    let mut store: HashMap<PeerId, Vec<ChatMessage>> = HashMap::new();
    let mk = |id: i32,
              peer_id: PeerId,
              sender: &str,
              seed: u64,
              outgoing: bool,
              text: &str,
              ts: i64,
              reply_to_id: Option<i32>,
              media_kind: MediaKind,
              media_label: Option<&str>,
              reactions: Vec<(&str, i32, bool)>| {
        let spid = PeerId::user_unchecked(seed as i64 + 5000);
        ChatMessage {
        id,
        peer_id,
        sender: sender.to_string(),
        sender_peer_id: if outgoing { None } else { Some(spid) },
        sender_color_seed: seed,
        outgoing,
        text: text.to_string(),
        time_str: format_time(ts),
        timestamp: ts,
        reply_to_id,
        media_kind,
        media_label: media_label.map(ToOwned::to_owned),
        web_url: if media_kind == MediaKind::WebPage {
            Some("https://github.com/Frosti198/tg-rust".to_string())
        } else {
            None
        },
        web_title: if media_kind == MediaKind::WebPage {
            Some("Frosti198/tg-rust — Material You Telegram in Rust".to_string())
        } else {
            None
        },
        has_preview: matches!(media_kind, MediaKind::Photo | MediaKind::Sticker),
        has_downloadable_media: matches!(
            media_kind,
            MediaKind::Photo | MediaKind::Video | MediaKind::Voice | MediaKind::Document
        ),
        reactions: reactions
            .into_iter()
            .map(|(e, c, ch)| ReactionItem {
                emoji: e.to_string(),
                count: c,
                chosen: ch,
            })
            .collect(),
        edited: false,
    }
    };

    store.insert(
        p_design,
        vec![
            mk(101, p_design, "Дана", 2, false, "Привет! Пробовали новый стиль Mochy Music (Material 3 Expressive)?", yesterday - 1200, None, MediaKind::None, None, vec![("🔥", 2, false)]),
            mk(102, p_design, "You", 0, true, "Да, делаем прямо сейчас на чистом Rust + Wayland OpenGL.", yesterday - 1100, Some(101), MediaKind::None, None, vec![("👍", 3, true)]),
            mk(103, p_design, "Дана", 2, false, "Вот референс градиента — кликни, чтобы открыть Lightbox:", now - 480, None, MediaKind::Photo, Some("Photo (184 KB)"), vec![("❤️", 4, false)]),
            mk(104, p_design, "Дана", 2, false, "Голосовое с разбором цветов (нажми Play):", now - 440, None, MediaKind::Voice, Some("Voice · 0:18 · 42 KB"), vec![]),
            mk(105, p_design, "You", 0, true, "Кликни на шапку чата, чтобы открыть Info Drawer, или наведи на сообщение для быстрых реакций и Reply!", now - 60, None, MediaKind::WebPage, Some("GitHub"), vec![("🔥", 1, true)]),
        ],
    );

    store.insert(
        p_aitu,
        vec![
            mk(201, p_aitu, "Арман", 1, false, "У всех в универе Wi-Fi сегодня на 2 dBm режет?", now - 900, None, MediaKind::None, None, vec![]),
            mk(202, p_aitu, "You", 0, true, "Да, Cisco AP душит TX power. Прибил BSSID и поставил iwlmvm power_scheme=1 — отвалы пропали.", now - 820, Some(201), MediaKind::None, None, vec![("👍", 5, true)]),
            mk(203, p_aitu, "Тимур", 4, false, "Кто уже сдал лабу по сетям? Скиньте PDF-отчёт.", now - 180, None, MediaKind::Document, Some("lab4_networks.pdf · 1.4 MB"), vec![]),
        ],
    );

    store.insert(
        p_alex,
        vec![
            mk(301, p_alex, "Алихан", 3, false, "Скинь скрин нового клиента!", now - 700, None, MediaKind::None, None, vec![]),
            mk(302, p_alex, "You", 0, true, "Вот, с инлайн-фото, аватарами и Info Drawer:", now - 620, None, MediaKind::Photo, Some("Photo (210 KB)"), vec![("🔥", 2, false)]),
            mk(303, p_alex, "Алихан", 3, false, "Зацени билд на Rust, жрёт 24 МБ вместо 677! Напиши сюда — я отвечу в демо.", now - 420, None, MediaKind::None, None, vec![]),
        ],
    );

    store.insert(
        p_saved,
        vec![
            mk(401, p_saved, "You", 0, true, "asm-ls: 4,176 B, 15.95x faster than eza", yesterday, None, MediaKind::None, None, vec![]),
            mk(402, p_saved, "You", 0, true, "zram-generator: lz4 + zstd(level=6) active, 15m recompress timer", now - 900, None, MediaKind::None, None, vec![]),
        ],
    );

    store.insert(
        p_cachy,
        vec![
            mk(501, p_cachy, "CachyOS & Linux", 5, false, "Kernel 7.3.8-bore + ZRAM multi-comp benchmarks: LZ4 hot path + ZSTD-6 idle recompression cuts latency by 5x.", now - 3600, None, MediaKind::None, None, vec![("🔥", 24, false)]),
        ],
    );

    store.insert(
        p_rust,
        vec![
            mk(601, p_rust, "Rustaceans", 1, false, "eframe 0.38 native Wayland + grammers 0.12 pure-Rust MTProto 2.0 — zero Qt, zero TDLib, 7.1 MB single binary.", yesterday, None, MediaKind::None, None, vec![("❤️", 19, true)]),
        ],
    );

    let mut next_id = 1000i32;

    emit(&evt_tx, &ctx, TgEvent::Connected { me_name: "Demo Mode".to_string() });
    emit(&evt_tx, &ctx, TgEvent::DialogsLoaded(dialogs.clone()));
    emit(&evt_tx, &ctx, TgEvent::Status("Demo Mode · Click header for Info · Hover messages for actions".to_string()));

    if let Some(msgs) = store.get(&p_design).cloned() {
        emit(&evt_tx, &ctx, TgEvent::HistoryLoaded { peer_id: p_design, messages: msgs, prepend: false, reached_top: false });
    }

    while let Some(cmd) = cmd_rx.recv().await {
        match cmd {
            TgCmd::Shutdown => break,
            TgCmd::OpenChat { peer_id, .. } => {
                let msgs = store.get(&peer_id).cloned().unwrap_or_default();
                emit(&evt_tx, &ctx, TgEvent::HistoryLoaded { peer_id, messages: msgs, prepend: false, reached_top: false });
            }
            TgCmd::LoadAvatar { peer_id, .. } => {
                let (w, h, rgba) = generate_demo_avatar(peer_id.bare_id().unwrap_or(0) as u64);
                emit(&evt_tx, &ctx, TgEvent::AvatarLoaded { peer_id, width: w, height: h, rgba });
            }
            TgCmd::LoadPeerInfo { peer_id, .. } => {
                if let Some(d) = dialogs.iter().find(|x| x.peer_id == peer_id) {
                    let bio = match d.kind {
                        ChatKind::User => Some("Rust & Systems Engineering · CachyOS / Niri / Ryzen 7840HS".to_string()),
                        ChatKind::Group => Some("Обсуждение Material You, Rust GUI и системных оптимизаций.".to_string()),
                        ChatKind::Channel => Some("Официальный канал обновлений и бенчмарков.".to_string()),
                    };
                    let members = match d.kind {
                        ChatKind::Group => Some(42),
                        ChatKind::Channel => Some(18400),
                        ChatKind::User => None,
                    };
                    emit(
                        &evt_tx,
                        &ctx,
                        TgEvent::PeerInfoLoaded(PeerProfileInfo {
                            peer_id,
                            username: d.username.clone(),
                            phone: if d.kind == ChatKind::User { Some("+7 700 *** ** 42".to_string()) } else { None },
                            status_text: d.status_text.clone(),
                            is_online: d.is_online,
                            bio,
                            members_count: members,
                        }),
                    );
                }
            }
            TgCmd::SearchInChat { peer_id, query, .. } => {
                let q = query.to_lowercase();
                let found = store
                    .get(&peer_id)
                    .map(|list| list.iter().filter(|m| m.text.to_lowercase().contains(&q)).cloned().collect())
                    .unwrap_or_default();
                emit(&evt_tx, &ctx, TgEvent::SearchResults { peer_id, messages: found });
            }
            TgCmd::LoadOlder { peer_id, offset_id, .. } => {
                let older = mk(offset_id - 1, peer_id, "Archive", 5, false, "Earlier history message loaded in demo.", yesterday - 7200, None, MediaKind::None, None, vec![]);
                store.entry(peer_id).or_default().insert(0, older.clone());
                emit(&evt_tx, &ctx, TgEvent::HistoryLoaded { peer_id, messages: vec![older], prepend: true, reached_top: true });
            }
            TgCmd::SendMessage { peer_id, text, reply_to, .. } => {
                next_id += 1;
                let ts = Local::now().timestamp();
                let msg = mk(next_id, peer_id, "You", 0, true, &text, ts, reply_to, MediaKind::None, None, vec![]);
                store.entry(peer_id).or_default().push(msg.clone());
                emit(&evt_tx, &ctx, TgEvent::IncomingMessage(msg));

                if peer_id == p_alex || peer_id == p_design {
                    let reply_id = next_id;
                    let tx2 = evt_tx.clone();
                    let ctx2 = ctx.clone();
                    let who = if peer_id == p_alex { "Алихан" } else { "Дана" }.to_string();
                    let seed = if peer_id == p_alex { 3 } else { 2 };
                    next_id += 1;
                    let bot_id = next_id;
                    tokio::spawn(async move {
                        tokio::time::sleep(Duration::from_millis(850)).await;
                        let now_ts = Local::now().timestamp();
                        let reply = ChatMessage {
                            id: bot_id,
                            peer_id,
                            sender: who,
                            sender_peer_id: None,
                            sender_color_seed: seed,
                            outgoing: false,
                            text: format!("Принято в демо! «{}» — всё работает плавно.", text),
                            time_str: format_time(now_ts),
                            timestamp: now_ts,
                            reply_to_id: Some(reply_id),
                            media_kind: MediaKind::None,
                            media_label: None,
                            web_url: None,
                            web_title: None,
                            has_preview: false,
                            has_downloadable_media: false,
                            reactions: Vec::new(),
                            edited: false,
                        };
                        emit(&tx2, &ctx2, TgEvent::IncomingMessage(reply));
                    });
                }
            }
            TgCmd::SendFile { peer_id, path, caption, .. } => {
                next_id += 1;
                let ts = Local::now().timestamp();
                let fname = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
                let msg = mk(next_id, peer_id, "You", 0, true, &caption, ts, None, MediaKind::Document, Some(fname), vec![]);
                store.entry(peer_id).or_default().push(msg.clone());
                emit(&evt_tx, &ctx, TgEvent::IncomingMessage(msg));
            }
            TgCmd::ReactMessage { peer_id, msg_id, emoji, remove, .. } => {
                emit(&evt_tx, &ctx, TgEvent::ReactionUpdated { peer_id, msg_id, emoji, removed: remove });
            }
            TgCmd::ForwardMessage { msg_id, .. } => {
                emit(&evt_tx, &ctx, TgEvent::Status(format!("Forwarded message #{msg_id} (demo)")));
            }
            TgCmd::PinMessage { msg_id, .. } => {
                emit(&evt_tx, &ctx, TgEvent::Status(format!("Pinned message #{msg_id} (demo)")));
            }
            TgCmd::EditMessage { peer_id, msg_id, text, .. } => {
                if let Some(list) = store.get_mut(&peer_id)
                    && let Some(m) = list.iter_mut().find(|m| m.id == msg_id)
                {
                    m.text = text.clone();
                    m.edited = true;
                    emit(&evt_tx, &ctx, TgEvent::EditedMessage(m.clone()));
                }
            }
            TgCmd::DeleteMessage { peer_id, msg_id, .. } => {
                if let Some(list) = store.get_mut(&peer_id) {
                    list.retain(|m| m.id != msg_id);
                }
                emit(&evt_tx, &ctx, TgEvent::DeletedMessages { peer_id: Some(peer_id), ids: vec![msg_id] });
            }
            TgCmd::LoadMediaPreview { msg_id, .. } => {
                let (w, h, rgba) = generate_demo_photo((msg_id % 2) as u8);
                emit(&evt_tx, &ctx, TgEvent::MediaPreviewLoaded { msg_id, width: w, height: h, rgba });
            }
            TgCmd::DownloadAndOpenMedia { msg_id, play_audio, .. } => {
                let kind = if play_audio { "audio" } else { "media" };
                emit(&evt_tx, &ctx, TgEvent::Status(format!("Demo {kind} #{msg_id} (offline preview)")));
            }
            _ => {}
        }
    }
}
