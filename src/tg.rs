use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use chrono::{DateTime, Local};
use eframe::egui;
use grammers_client::media::Media;
use grammers_client::message::{InputMessage, InputReactions, Message};
use grammers_client::peer::Peer;
use grammers_client::update::Update;
use grammers_client::{Client, SignInError, tl};
use grammers_mtsender::{SenderPool, UpdatesConfiguration};
use grammers_session::types::{PeerId, PeerKind, PeerRef};
use tokio::sync::{Mutex as AsyncMutex, Semaphore, mpsc};

use crate::config::Config;
use crate::icons::circular_avatar_rgba;
use crate::session::JsonFileSession;

pub const MAX_DIALOGS: usize = 80;
pub const INITIAL_PAGE_SIZE: usize = 30;
pub const OLDER_PAGE_SIZE: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatKind {
    User,
    Group,
    Channel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    None,
    Photo,
    Sticker,
    Video,
    Voice,
    Document,
    WebPage,
    Other,
}

#[derive(Debug, Clone)]
pub struct ReactionItem {
    pub emoji: String,
    pub count: i32,
    pub chosen: bool,
}

#[derive(Debug, Clone)]
pub struct PeerProfileInfo {
    pub peer_id: PeerId,
    pub username: Option<String>,
    pub phone: Option<String>,
    pub status_text: String,
    pub is_online: bool,
    pub bio: Option<String>,
    pub members_count: Option<i32>,
}

#[derive(Debug, Clone)]
pub struct DialogItem {
    pub peer_id: PeerId,
    pub peer_ref: PeerRef,
    pub title: String,
    pub kind: ChatKind,
    pub username: Option<String>,
    pub status_text: String,
    pub is_online: bool,
    pub unread: i32,
    pub pinned: bool,
    pub preview: String,
    pub time_str: String,
    pub last_ts: i64,
}

#[derive(Debug, Clone)]
pub struct ChatMessage {
    pub id: i32,
    pub peer_id: PeerId,
    pub sender: String,
    pub sender_peer_id: Option<PeerId>,
    pub sender_color_seed: u64,
    pub outgoing: bool,
    pub text: String,
    pub time_str: String,
    pub timestamp: i64,
    pub reply_to_id: Option<i32>,
    pub media_kind: MediaKind,
    pub media_label: Option<String>,
    pub web_url: Option<String>,
    pub web_title: Option<String>,
    pub has_preview: bool,
    pub has_downloadable_media: bool,
    pub reactions: Vec<ReactionItem>,
    pub edited: bool,
}

#[derive(Debug)]
pub enum TgCmd {
    SubmitPhone(String),
    SubmitCode(String),
    SubmitPassword(String),
    LoadDialogs,
    OpenChat {
        peer_ref: PeerRef,
        peer_id: PeerId,
    },
    LoadPeerInfo {
        peer_ref: PeerRef,
        peer_id: PeerId,
    },
    LoadAvatar {
        peer_ref: Option<PeerRef>,
        peer_id: PeerId,
    },
    LoadOlder {
        peer_ref: PeerRef,
        peer_id: PeerId,
        offset_id: i32,
    },
    SearchInChat {
        peer_ref: PeerRef,
        peer_id: PeerId,
        query: String,
    },
    SendMessage {
        peer_ref: PeerRef,
        peer_id: PeerId,
        text: String,
        reply_to: Option<i32>,
    },
    SendFile {
        peer_ref: PeerRef,
        peer_id: PeerId,
        path: PathBuf,
        caption: String,
    },
    EditMessage {
        peer_ref: PeerRef,
        peer_id: PeerId,
        msg_id: i32,
        text: String,
    },
    DeleteMessage {
        peer_ref: PeerRef,
        peer_id: PeerId,
        msg_id: i32,
    },
    ReactMessage {
        peer_ref: PeerRef,
        peer_id: PeerId,
        msg_id: i32,
        emoji: String,
        remove: bool,
    },
    ForwardMessage {
        from_peer: PeerRef,
        to_peer: PeerRef,
        msg_id: i32,
    },
    PinMessage {
        peer_ref: PeerRef,
        msg_id: i32,
    },
    LoadMediaPreview {
        peer_ref: PeerRef,
        peer_id: PeerId,
        msg_id: i32,
        kind: MediaKind,
    },
    DownloadAndOpenMedia {
        peer_ref: PeerRef,
        peer_id: PeerId,
        msg_id: i32,
        play_audio: bool,
    },
    Shutdown,
}

#[derive(Debug)]
pub enum TgEvent {
    NeedPhone,
    NeedCode,
    NeedPassword { hint: String },
    AuthError(String),
    Connected { me_name: String },
    DialogsLoaded(Vec<DialogItem>),
    PeerInfoLoaded(PeerProfileInfo),
    AvatarLoaded {
        peer_id: PeerId,
        width: usize,
        height: usize,
        rgba: Vec<u8>,
    },
    HistoryLoaded {
        peer_id: PeerId,
        messages: Vec<ChatMessage>,
        prepend: bool,
        reached_top: bool,
    },
    SearchResults {
        peer_id: PeerId,
        messages: Vec<ChatMessage>,
    },
    IncomingMessage(ChatMessage),
    EditedMessage(ChatMessage),
    DeletedMessages {
        peer_id: Option<PeerId>,
        ids: Vec<i32>,
    },
    ReactionUpdated {
        peer_id: PeerId,
        msg_id: i32,
        emoji: String,
        removed: bool,
    },
    MediaPreviewLoaded {
        msg_id: i32,
        width: usize,
        height: usize,
        rgba: Vec<u8>,
    },
    Status(String),
    Error(String),
}

pub fn format_time(ts: i64) -> String {
    if ts == 0 {
        return String::new();
    }
    DateTime::from_timestamp(ts, 0)
        .map(|dt| dt.with_timezone(&Local).format("%H:%M").to_string())
        .unwrap_or_default()
}

pub fn format_bytes(bytes: usize) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

fn format_user_status(peer: &Peer) -> (String, bool) {
    match peer {
        Peer::User(u) => match u.status() {
            tl::enums::UserStatus::Online(_) => ("online".to_string(), true),
            tl::enums::UserStatus::Offline(o) => (
                format!("last seen {}", format_time(o.was_online as i64)),
                false,
            ),
            tl::enums::UserStatus::Recently(_) => ("last seen recently".to_string(), false),
            tl::enums::UserStatus::LastWeek(_) => ("last seen within a week".to_string(), false),
            tl::enums::UserStatus::LastMonth(_) => ("last seen within a month".to_string(), false),
            tl::enums::UserStatus::Empty => ("offline".to_string(), false),
        },
        Peer::Group(_) => ("Group chat".to_string(), false),
        Peer::Channel(_) => ("Channel".to_string(), false),
        Peer::Community(_) => ("Community".to_string(), false),
    }
}

fn extract_reactions(msg: &Message) -> Vec<ReactionItem> {
    let mut out = Vec::new();
    if let tl::enums::Message::Message(tl::types::Message {
        reactions: Some(tl::enums::MessageReactions::Reactions(r)),
        ..
    }) = &msg.raw
    {
        for rc in &r.results {
            let tl::enums::ReactionCount::Count(c) = rc;
            if let tl::enums::Reaction::Emoji(e) = &c.reaction {
                out.push(ReactionItem {
                    emoji: e.emoticon.clone(),
                    count: c.count,
                    chosen: c.chosen_order.is_some(),
                });
            }
        }
    }
    out
}

fn describe_media(media: &Media) -> (MediaKind, String, bool, bool, Option<String>, Option<String>, String) {
    match media {
        Media::Photo(p) => {
            let sz = p.size().map(format_bytes).unwrap_or_default();
            let label = if sz.is_empty() {
                "Photo".to_string()
            } else {
                format!("Photo ({sz})")
            };
            (MediaKind::Photo, label, true, true, None, None, "jpg".to_string())
        }
        Media::Sticker(s) => {
            let is_static = !s.is_animated();
            let label = format!("Sticker {}", s.emoji());
            (
                MediaKind::Sticker,
                label,
                is_static,
                false,
                None,
                None,
                "webp".to_string(),
            )
        }
        Media::Document(d) => {
            let name = d.name().unwrap_or("file");
            let mime = d.mime_type().unwrap_or("");
            let sz = d.size().map(format_bytes).unwrap_or_default();
            let has_thumb = !d.thumbs().is_empty();
            let ext = name
                .rsplit_once('.')
                .map(|(_, e)| e.to_string())
                .or_else(|| mime.split_once('/').map(|(_, sub)| sub.to_string()))
                .unwrap_or_else(|| "bin".to_string());

            if mime.starts_with("audio/") || name.ends_with(".ogg") || name.ends_with(".oga") {
                let dur = d
                    .duration()
                    .map(|s| format!("{}:{:02}", (s as u64) / 60, (s as u64) % 60))
                    .unwrap_or_else(|| "Audio".to_string());
                let label = if sz.is_empty() {
                    format!("Voice / Audio · {dur}")
                } else {
                    format!("Voice / Audio · {dur} · {sz}")
                };
                (MediaKind::Voice, label, false, true, None, None, ext)
            } else if mime.starts_with("video/") {
                let dur = d
                    .duration()
                    .map(|s| format!("{}:{:02}", (s as u64) / 60, (s as u64) % 60))
                    .unwrap_or_default();
                let label = format!("Video · {dur} · {sz}");
                (MediaKind::Video, label, has_thumb, true, None, None, ext)
            } else if mime.starts_with("image/") {
                let label = format!("Image: {name} ({sz})");
                (MediaKind::Photo, label, true, true, None, None, ext)
            } else {
                let label = if sz.is_empty() {
                    name.to_string()
                } else {
                    format!("{name} · {sz}")
                };
                (MediaKind::Document, label, has_thumb, true, None, None, ext)
            }
        }
        Media::WebPage(wp) => {
            if let tl::enums::WebPage::Page(w) = &wp.raw.webpage {
                let title = w
                    .title
                    .clone()
                    .or_else(|| w.site_name.clone())
                    .unwrap_or_else(|| w.url.clone());
                return (
                    MediaKind::WebPage,
                    w.site_name.clone().unwrap_or_else(|| "Link".to_string()),
                    false,
                    false,
                    Some(w.url.clone()),
                    Some(title),
                    String::new(),
                );
            }
            (MediaKind::Other, "Link".to_string(), false, false, None, None, String::new())
        }
        Media::Contact(c) => (
            MediaKind::Other,
            format!("Contact: {}", c.first_name()),
            false,
            false,
            None,
            None,
            String::new(),
        ),
        Media::Poll(_) => (MediaKind::Other, "Poll".to_string(), false, false, None, None, String::new()),
        Media::Geo(_) | Media::GeoLive(_) => (MediaKind::Other, "Location".to_string(), false, false, None, None, String::new()),
        Media::Dice(d) => (
            MediaKind::Other,
            format!("Dice {} = {}", d.emoji(), d.value()),
            false,
            false,
            None,
            None,
            String::new(),
        ),
        Media::Venue(v) => (
            MediaKind::Other,
            format!("Venue: {}", v.title()),
            false,
            false,
            None,
            None,
            String::new(),
        ),
        _ => (MediaKind::Other, "Attachment".to_string(), false, false, None, None, String::new()),
    }
}

fn convert_message(msg: &Message, my_name: &str) -> ChatMessage {
    let ts = msg.date().as_second();
    let outgoing = msg.outgoing();
    let sender = if outgoing {
        my_name.to_string()
    } else if let Some(s) = msg.sender() {
        s.name()
            .filter(|n| !n.is_empty())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| format!("id:{}", s.id().bare_id().unwrap_or(0)))
    } else if let Some(author) = msg.post_author() {
        author.to_string()
    } else if let Some(p) = msg.peer() {
        p.name().unwrap_or("Channel").to_string()
    } else {
        "Unknown".to_string()
    };

    let seed = msg
        .sender_id()
        .and_then(|id| id.bare_id())
        .or_else(|| msg.peer_id().bare_id())
        .unwrap_or(0) as u64;

    let (media_kind, media_label, has_preview, has_downloadable_media, web_url, web_title) =
        match msg.media() {
            Some(ref m) => {
                let (mk, lbl, prev, dl, url, title, _) = describe_media(m);
                (mk, Some(lbl), prev, dl, url, title)
            }
            None => (MediaKind::None, None, false, false, None, None),
        };

    ChatMessage {
        id: msg.id(),
        peer_id: msg.peer_id(),
        sender,
        sender_peer_id: msg.sender_id(),
        sender_color_seed: seed,
        outgoing,
        text: msg.text().to_string(),
        time_str: format_time(ts),
        timestamp: ts,
        reply_to_id: msg.reply_to_message_id(),
        media_kind,
        media_label,
        web_url,
        web_title,
        has_preview,
        has_downloadable_media,
        reactions: extract_reactions(msg),
        edited: msg.edit_date().is_some(),
    }
}

fn peer_kind(id: PeerId) -> ChatKind {
    match id.kind() {
        PeerKind::Chat => ChatKind::Group,
        PeerKind::Channel => ChatKind::Channel,
        _ => ChatKind::User,
    }
}

fn emit(evt_tx: &mpsc::UnboundedSender<TgEvent>, ctx: &egui::Context, evt: TgEvent) {
    let _ = evt_tx.send(evt);
    ctx.request_repaint();
}

pub async fn run_tg_worker(
    cfg: Config,
    ctx: egui::Context,
    mut cmd_rx: mpsc::UnboundedReceiver<TgCmd>,
    evt_tx: mpsc::UnboundedSender<TgEvent>,
) {
    let session = match JsonFileSession::open(&cfg.session_path) {
        Ok(s) => Arc::new(s),
        Err(e) => {
            emit(&evt_tx, &ctx, TgEvent::Error(format!("Session open error: {e}")));
            return;
        }
    };

    let SenderPool {
        runner,
        updates,
        handle,
    } = SenderPool::new(Arc::clone(&session), cfg.api_id);
    let client = Client::new(handle.clone());
    let pool_task = tokio::spawn(runner.run());

    let authed = match client.is_authorized().await {
        Ok(a) => a,
        Err(e) => {
            emit(&evt_tx, &ctx, TgEvent::Error(format!("Connection failed: {e}")));
            handle.quit();
            let _ = pool_task.await;
            return;
        }
    };

    if !authed {
        emit(&evt_tx, &ctx, TgEvent::NeedPhone);
        let mut login_token = None;
        let mut pw_token = None;

        loop {
            let Some(cmd) = cmd_rx.recv().await else {
                handle.quit();
                let _ = pool_task.await;
                return;
            };
            match cmd {
                TgCmd::Shutdown => {
                    handle.quit();
                    let _ = pool_task.await;
                    return;
                }
                TgCmd::SubmitPhone(phone) => {
                    match client.request_login_code(phone.trim(), &cfg.api_hash).await {
                        Ok(tok) => {
                            login_token = Some(tok);
                            emit(&evt_tx, &ctx, TgEvent::NeedCode);
                        }
                        Err(e) => emit(&evt_tx, &ctx, TgEvent::AuthError(format!("Phone error: {e}"))),
                    }
                }
                TgCmd::SubmitCode(code) => {
                    let Some(ref tok) = login_token else {
                        emit(&evt_tx, &ctx, TgEvent::NeedPhone);
                        continue;
                    };
                    match client.sign_in(tok, code.trim()).await {
                        Ok(_) => {
                            let _ = session.save();
                            break;
                        }
                        Err(SignInError::PasswordRequired(pwt)) => {
                            let hint = pwt.hint().unwrap_or("none").to_string();
                            pw_token = Some(pwt);
                            emit(&evt_tx, &ctx, TgEvent::NeedPassword { hint });
                        }
                        Err(e) => emit(&evt_tx, &ctx, TgEvent::AuthError(format!("Code error: {e}"))),
                    }
                }
                TgCmd::SubmitPassword(pw) => {
                    let Some(pwt) = pw_token.take() else {
                        emit(&evt_tx, &ctx, TgEvent::NeedPhone);
                        continue;
                    };
                    match client.check_password(pwt, pw.trim()).await {
                        Ok(_) => {
                            let _ = session.save();
                            break;
                        }
                        Err(e) => {
                            emit(&evt_tx, &ctx, TgEvent::AuthError(format!("2FA failed: {e}")));
                            emit(&evt_tx, &ctx, TgEvent::NeedPhone);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    let me_name = match client.get_me().await {
        Ok(me) => {
            let n = me.full_name();
            if n.trim().is_empty() { "You".to_string() } else { n }
        }
        Err(e) => {
            emit(&evt_tx, &ctx, TgEvent::Error(format!("get_me failed: {e}")));
            handle.quit();
            let _ = pool_task.await;
            return;
        }
    };
    emit(&evt_tx, &ctx, TgEvent::Connected { me_name: me_name.clone() });

    let mut update_stream = match client
        .stream_updates(updates, UpdatesConfiguration { catch_up: false })
        .await
    {
        Ok(s) => s,
        Err(e) => {
            emit(&evt_tx, &ctx, TgEvent::Error(format!("Updates error: {e}")));
            handle.quit();
            let _ = pool_task.await;
            return;
        }
    };

    let avatars_dir = cfg.media_cache_dir.join("avatars");
    let _ = std::fs::create_dir_all(&avatars_dir);
    let _ = std::fs::create_dir_all(&cfg.media_cache_dir);
    let media_sem = Arc::new(Semaphore::new(3));
    let avatar_sem = Arc::new(Semaphore::new(2));
    let media_cache: Arc<AsyncMutex<HashMap<(PeerId, i32), Media>>> =
        Arc::new(AsyncMutex::new(HashMap::new()));
    let open_gen = Arc::new(AtomicU64::new(0));

    let mut peer_names: HashMap<PeerId, String> = HashMap::new();
    load_dialogs(&client, &evt_tx, &ctx, &mut peer_names).await;
    let _ = session.save();

    loop {
        tokio::select! {
            maybe_cmd = cmd_rx.recv() => {
                let Some(cmd) = maybe_cmd else { break; };
                match cmd {
                    TgCmd::Shutdown => break,
                    TgCmd::LoadDialogs => {
                        load_dialogs(&client, &evt_tx, &ctx, &mut peer_names).await;
                        let _ = session.save();
                    }
                    TgCmd::OpenChat { peer_ref, peer_id } => {
                        let my_gen = open_gen.fetch_add(1, Ordering::SeqCst) + 1;
                        let c = client.clone();
                        let mn = me_name.clone();
                        let tx = evt_tx.clone();
                        let cx = ctx.clone();
                        let mc = Arc::clone(&media_cache);
                        let og = Arc::clone(&open_gen);
                        tokio::spawn(async move {
                            load_history(&c, peer_ref, peer_id, None, &mn, &tx, &cx, &mc, Some((og, my_gen))).await;
                        });
                        let c_read = client.clone();
                        tokio::spawn(async move {
                            let _ = c_read.mark_as_read(peer_ref).await;
                        });
                    }
                    TgCmd::LoadPeerInfo { peer_ref, peer_id } => {
                        let c = client.clone();
                        let tx = evt_tx.clone();
                        let cx = ctx.clone();
                        tokio::spawn(async move {
                            load_peer_info(&c, peer_ref, peer_id, &tx, &cx).await;
                        });
                    }
                    TgCmd::LoadAvatar { peer_ref, peer_id } => {
                        let c = client.clone();
                        let sess = Arc::clone(&session);
                        let tx = evt_tx.clone();
                        let cx = ctx.clone();
                        let dir = avatars_dir.clone();
                        let sem = Arc::clone(&avatar_sem);
                        tokio::spawn(async move {
                            let _permit = sem.acquire_owned().await;
                            let resolved = match peer_ref {
                                Some(pr) => Some(pr),
                                None => grammers_session::Session::peer_ref(&*sess, peer_id)
                                    .await
                                    .ok()
                                    .flatten(),
                            };
                            if let Some(pr) = resolved {
                                load_avatar(&c, &dir, pr, peer_id, &tx, &cx).await;
                            }
                        });
                    }
                    TgCmd::LoadOlder { peer_ref, peer_id, offset_id } => {
                        let c = client.clone();
                        let mn = me_name.clone();
                        let tx = evt_tx.clone();
                        let cx = ctx.clone();
                        let mc = Arc::clone(&media_cache);
                        tokio::spawn(async move {
                            load_history(&c, peer_ref, peer_id, Some(offset_id), &mn, &tx, &cx, &mc, None).await;
                        });
                    }
                    TgCmd::SearchInChat { peer_ref, peer_id, query } => {
                        let c = client.clone();
                        let tx = evt_tx.clone();
                        let cx = ctx.clone();
                        let mn = me_name.clone();
                        tokio::spawn(async move {
                            search_in_chat(&c, peer_ref, peer_id, &query, &mn, &tx, &cx).await;
                        });
                    }
                    TgCmd::SendMessage { peer_ref, peer_id, text, reply_to } => {
                        let mut input = InputMessage::new().text(text);
                        if let Some(rid) = reply_to {
                            input = input.reply_to(Some(rid));
                        }
                        match client.send_message(peer_ref, input).await {
                            Ok(sent) => {
                                let mut cm = convert_message(&sent, &me_name);
                                cm.peer_id = peer_id;
                                cm.outgoing = true;
                                emit(&evt_tx, &ctx, TgEvent::IncomingMessage(cm));
                            }
                            Err(e) => emit(&evt_tx, &ctx, TgEvent::Error(format!("Send failed: {e}"))),
                        }
                    }
                    TgCmd::SendFile { peer_ref, peer_id, path, caption } => {
                        let c = client.clone();
                        let tx = evt_tx.clone();
                        let cx = ctx.clone();
                        let mn = me_name.clone();
                        tokio::spawn(async move {
                            emit(&tx, &cx, TgEvent::Status(format!("Uploading {}...", path.display())));
                            match c.upload_file(&path).await {
                                Ok(uploaded) => {
                                    let is_img = path
                                        .extension()
                                        .and_then(|e| e.to_str())
                                        .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "jpg" | "jpeg" | "png" | "webp"));
                                    let mut msg = InputMessage::new().text(caption);
                                    msg = if is_img { msg.photo(uploaded) } else { msg.document(uploaded) };
                                    match c.send_message(peer_ref, msg).await {
                                        Ok(sent) => {
                                            let mut cm = convert_message(&sent, &mn);
                                            cm.peer_id = peer_id;
                                            cm.outgoing = true;
                                            emit(&tx, &cx, TgEvent::IncomingMessage(cm));
                                            emit(&tx, &cx, TgEvent::Status("File sent".to_string()));
                                        }
                                        Err(e) => emit(&tx, &cx, TgEvent::Error(format!("Send file failed: {e}"))),
                                    }
                                }
                                Err(e) => emit(&tx, &cx, TgEvent::Error(format!("Upload failed: {e}"))),
                            }
                        });
                    }
                    TgCmd::EditMessage { peer_ref, peer_id, msg_id, text } => {
                        match client.edit_message(peer_ref, msg_id, InputMessage::new().text(text.clone())).await {
                            Ok(()) => {
                                let edited = ChatMessage {
                                    id: msg_id,
                                    peer_id,
                                    sender: me_name.clone(),
                                    sender_peer_id: None,
                                    sender_color_seed: 0,
                                    outgoing: true,
                                    text,
                                    time_str: format_time(Local::now().timestamp()),
                                    timestamp: Local::now().timestamp(),
                                    reply_to_id: None,
                                    media_kind: MediaKind::None,
                                    media_label: None,
                                    web_url: None,
                                    web_title: None,
                                    has_preview: false,
                                    has_downloadable_media: false,
                                    reactions: Vec::new(),
                                    edited: true,
                                };
                                emit(&evt_tx, &ctx, TgEvent::EditedMessage(edited));
                                emit(&evt_tx, &ctx, TgEvent::Status("Message edited".to_string()));
                            }
                            Err(e) => emit(&evt_tx, &ctx, TgEvent::Error(format!("Edit failed: {e}"))),
                        }
                    }
                    TgCmd::DeleteMessage { peer_ref, peer_id, msg_id } => {
                        match client.delete_messages(peer_ref, &[msg_id]).await {
                            Ok(_) => {
                                emit(&evt_tx, &ctx, TgEvent::DeletedMessages {
                                    peer_id: Some(peer_id),
                                    ids: vec![msg_id],
                                });
                                emit(&evt_tx, &ctx, TgEvent::Status("Message deleted".to_string()));
                            }
                            Err(e) => emit(&evt_tx, &ctx, TgEvent::Error(format!("Delete failed: {e}"))),
                        }
                    }
                    TgCmd::ReactMessage { peer_ref, peer_id, msg_id, emoji, remove } => {
                        let req = if remove {
                            InputReactions::remove()
                        } else {
                            InputReactions::emoticon(emoji.clone())
                        };
                        match client.send_reactions(peer_ref, msg_id, req).await {
                            Ok(()) => emit(&evt_tx, &ctx, TgEvent::ReactionUpdated {
                                peer_id,
                                msg_id,
                                emoji,
                                removed: remove,
                            }),
                            Err(e) => emit(&evt_tx, &ctx, TgEvent::Error(format!("Reaction failed: {e}"))),
                        }
                    }
                    TgCmd::ForwardMessage { from_peer, to_peer, msg_id } => {
                        match client.forward_messages(to_peer, &[msg_id], from_peer).await {
                            Ok(_) => emit(&evt_tx, &ctx, TgEvent::Status("Message forwarded".to_string())),
                            Err(e) => emit(&evt_tx, &ctx, TgEvent::Error(format!("Forward failed: {e}"))),
                        }
                    }
                    TgCmd::PinMessage { peer_ref, msg_id } => {
                        match client.pin_message(peer_ref, msg_id).await {
                            Ok(()) => emit(&evt_tx, &ctx, TgEvent::Status(format!("Pinned message #{msg_id}"))),
                            Err(e) => emit(&evt_tx, &ctx, TgEvent::Error(format!("Pin failed: {e}"))),
                        }
                    }
                    TgCmd::LoadMediaPreview { peer_ref, peer_id, msg_id, kind } => {
                        let c = client.clone();
                        let tx = evt_tx.clone();
                        let cx = ctx.clone();
                        let dir = cfg.media_cache_dir.clone();
                        let sem = Arc::clone(&media_sem);
                        let mc = Arc::clone(&media_cache);
                        tokio::spawn(async move {
                            let _permit = sem.acquire_owned().await;
                            load_media_preview(&c, &dir, peer_ref, peer_id, msg_id, kind, &mc, &tx, &cx).await;
                        });
                    }
                    TgCmd::DownloadAndOpenMedia { peer_ref, peer_id, msg_id, play_audio } => {
                        let c = client.clone();
                        let tx = evt_tx.clone();
                        let cx = ctx.clone();
                        let dir = cfg.media_cache_dir.clone();
                        let mc = Arc::clone(&media_cache);
                        tokio::spawn(async move {
                            download_and_open(&c, &dir, peer_ref, peer_id, msg_id, play_audio, &mc, &tx, &cx).await;
                        });
                    }
                    _ => {}
                }
            }
            upd = update_stream.next() => {
                match upd {
                    Ok(Update::NewMessage(msg)) => {
                        if let Some(m) = msg.media() {
                            let mut guard = media_cache.lock().await;
                            if guard.len() > 400 {
                                guard.clear();
                            }
                            guard.insert((msg.peer_id(), msg.id()), m);
                        }
                        let cm = convert_message(&msg, &me_name);
                        if !cm.outgoing && matches!(cm.peer_id.kind(), PeerKind::User) {
                            let title = peer_names
                                .get(&cm.peer_id)
                                .cloned()
                                .unwrap_or_else(|| cm.sender.clone());
                            let body = if cm.text.is_empty() {
                                cm.media_label.clone().unwrap_or_else(|| "New message".to_string())
                            } else {
                                cm.text.chars().take(120).collect()
                            };
                            let _ = Command::new("notify-send")
                                .arg("-a").arg("tg-gui")
                                .arg(&title).arg(&body)
                                .spawn();
                        }
                        emit(&evt_tx, &ctx, TgEvent::IncomingMessage(cm));
                    }
                    Ok(Update::MessageEdited(msg)) => {
                        emit(&evt_tx, &ctx, TgEvent::EditedMessage(convert_message(&msg, &me_name)));
                    }
                    Ok(Update::MessageDeleted(del)) => {
                        emit(&evt_tx, &ctx, TgEvent::DeletedMessages {
                            peer_id: None,
                            ids: del.messages().to_vec(),
                        });
                    }
                    Ok(_) => {}
                    Err(e) => {
                        emit(&evt_tx, &ctx, TgEvent::Error(format!("Updates: {e}")));
                        break;
                    }
                }
            }
        }
    }

    let _ = update_stream.sync_update_state().await;
    let _ = session.save();
    handle.quit();
    let _ = pool_task.await;
}

async fn load_dialogs(
    client: &Client,
    evt_tx: &mpsc::UnboundedSender<TgEvent>,
    ctx: &egui::Context,
    peer_names: &mut HashMap<PeerId, String>,
) {
    let mut iter = client.iter_dialogs();
    let mut out = Vec::with_capacity(MAX_DIALOGS);

    while out.len() < MAX_DIALOGS {
        match iter.next().await {
            Ok(Some(dialog)) => {
                let peer = dialog.peer();
                let peer_id = dialog.peer_id();
                let peer_ref = dialog.peer_ref();
                let title = peer
                    .name()
                    .filter(|n| !n.is_empty())
                    .map(ToOwned::to_owned)
                    .unwrap_or_else(|| format!("Chat {}", peer_id.bare_id().unwrap_or(0)));
                peer_names.insert(peer_id, title.clone());

                let (status_text, is_online) = format_user_status(peer);
                let username = peer.username().map(ToOwned::to_owned);

                let (unread, pinned) = match &dialog.raw {
                    tl::enums::Dialog::Dialog(d) => (d.unread_count, d.pinned),
                    _ => (0, false),
                };

                let (preview, last_ts) = match &dialog.last_message {
                    Some(m) => {
                        let txt = m.text().replace('\n', " ");
                        let preview = if !txt.is_empty() {
                            txt
                        } else if let Some(ref media) = m.media() {
                            describe_media(media).1
                        } else {
                            String::new()
                        };
                        (preview, m.date().as_second())
                    }
                    None => (String::new(), 0),
                };

                out.push(DialogItem {
                    peer_id,
                    peer_ref,
                    title,
                    kind: peer_kind(peer_id),
                    username,
                    status_text,
                    is_online,
                    unread,
                    pinned,
                    preview,
                    time_str: format_time(last_ts),
                    last_ts,
                });
            }
            Ok(None) => break,
            Err(e) => {
                emit(evt_tx, ctx, TgEvent::Error(format!("Dialogs error: {e}")));
                break;
            }
        }
    }

    emit(evt_tx, ctx, TgEvent::DialogsLoaded(out));
}

async fn load_avatar(
    client: &Client,
    avatars_dir: &PathBuf,
    peer_ref: PeerRef,
    peer_id: PeerId,
    evt_tx: &mpsc::UnboundedSender<TgEvent>,
    ctx: &egui::Context,
) {
    let bare = peer_id.bare_id().unwrap_or(0);
    let dest = avatars_dir.join(format!("peer_{bare}.jpg"));

    if !dest.exists() {
        let mut iter = client.iter_profile_photos(peer_ref);
        let Ok(Some(photo)) = iter.next().await else {
            return;
        };
        if client.download_media(&photo, &dest).await.is_err() {
            return;
        }
    }

    let Ok(bytes) = std::fs::read(&dest) else { return; };
    let Ok(img) = image::load_from_memory(&bytes) else { return; };
    let (w, h, rgba) = circular_avatar_rgba(&img, 96);
    emit(evt_tx, ctx, TgEvent::AvatarLoaded { peer_id, width: w, height: h, rgba });
}

async fn load_peer_info(
    client: &Client,
    peer_ref: PeerRef,
    peer_id: PeerId,
    evt_tx: &mpsc::UnboundedSender<TgEvent>,
    ctx: &egui::Context,
) {
    let Ok(peer) = client.resolve_peer(peer_ref).await else {
        return;
    };
    let username = peer.username().map(ToOwned::to_owned);
    let (status_text, is_online) = format_user_status(&peer);
    let phone = match &peer {
        Peer::User(u) => u.phone().map(ToOwned::to_owned),
        _ => None,
    };

    let mut bio = None;
    let mut members_count = None;

    match peer_id.kind() {
        PeerKind::User => {
            let input: tl::enums::InputUser = peer_ref.into();
            if let Ok(tl::enums::users::UserFull::Full(full)) = client
                .invoke(&tl::functions::users::GetFullUser { id: input })
                .await
            {
                let tl::enums::UserFull::Full(uf) = full.full_user;
                bio = uf.about.filter(|s| !s.trim().is_empty());
            }
        }
        PeerKind::Channel => {
            let input: tl::enums::InputChannel = peer_ref.into();
            if let Ok(tl::enums::messages::ChatFull::Full(full)) = client
                .invoke(&tl::functions::channels::GetFullChannel { channel: input })
                .await
            {
                if let tl::enums::ChatFull::ChannelFull(cf) = full.full_chat {
                    if !cf.about.trim().is_empty() {
                        bio = Some(cf.about);
                    }
                    members_count = cf.participants_count;
                }
            }
        }
        PeerKind::Chat => {
            if let Some(chat_id) = peer_id.bare_id()
                && let Ok(tl::enums::messages::ChatFull::Full(full)) = client
                    .invoke(&tl::functions::messages::GetFullChat { chat_id })
                    .await
                && let tl::enums::ChatFull::Full(cf) = full.full_chat
            {
                if !cf.about.trim().is_empty() {
                    bio = Some(cf.about);
                }
                if let tl::enums::ChatParticipants::Participants(p) = cf.participants {
                    members_count = Some(p.participants.len() as i32);
                }
            }
        }
    }

    emit(
        evt_tx,
        ctx,
        TgEvent::PeerInfoLoaded(PeerProfileInfo {
            peer_id,
            username,
            phone,
            status_text,
            is_online,
            bio,
            members_count,
        }),
    );
}

async fn load_history(
    client: &Client,
    peer_ref: PeerRef,
    peer_id: PeerId,
    offset_id: Option<i32>,
    me_name: &str,
    evt_tx: &mpsc::UnboundedSender<TgEvent>,
    ctx: &egui::Context,
    media_cache: &Arc<AsyncMutex<HashMap<(PeerId, i32), Media>>>,
    gen_check: Option<(Arc<AtomicU64>, u64)>,
) {
    let page_sz = if offset_id.is_some() {
        OLDER_PAGE_SIZE
    } else {
        INITIAL_PAGE_SIZE
    };
    let mut iter = client.iter_messages(peer_ref).limit(page_sz);
    if let Some(oid) = offset_id {
        iter = iter.offset_id(oid);
    }

    let mut msgs = Vec::with_capacity(page_sz);
    let mut fetched_media: Vec<(i32, Media)> = Vec::new();
    loop {
        if let Some((ref og, my_gen)) = gen_check
            && og.load(Ordering::SeqCst) != my_gen
        {
            return;
        }
        match iter.next().await {
            Ok(Some(m)) => {
                if let Some(media) = m.media() {
                    fetched_media.push((m.id(), media));
                }
                let mut cm = convert_message(&m, me_name);
                cm.peer_id = peer_id;
                msgs.push(cm);
            }
            Ok(None) => break,
            Err(e) => {
                emit(evt_tx, ctx, TgEvent::Error(format!("History error: {e}")));
                break;
            }
        }
    }

    if !fetched_media.is_empty() {
        let mut guard = media_cache.lock().await;
        if guard.len() > 600 {
            guard.clear();
        }
        for (mid, media) in fetched_media {
            guard.insert((peer_id, mid), media);
        }
    }

    let reached_top = msgs.len() < page_sz;
    msgs.reverse();
    emit(
        evt_tx,
        ctx,
        TgEvent::HistoryLoaded {
            peer_id,
            messages: msgs,
            prepend: offset_id.is_some(),
            reached_top,
        },
    );
}

async fn search_in_chat(
    client: &Client,
    peer_ref: PeerRef,
    peer_id: PeerId,
    query: &str,
    me_name: &str,
    evt_tx: &mpsc::UnboundedSender<TgEvent>,
    ctx: &egui::Context,
) {
    let mut iter = client.search_messages(peer_ref).query(query);
    let mut msgs = Vec::new();
    while msgs.len() < 40 {
        match iter.next().await {
            Ok(Some(m)) => {
                let mut cm = convert_message(&m, me_name);
                cm.peer_id = peer_id;
                msgs.push(cm);
            }
            Ok(None) => break,
            Err(e) => {
                emit(evt_tx, ctx, TgEvent::Error(format!("Search error: {e}")));
                break;
            }
        }
    }
    msgs.reverse();
    emit(evt_tx, ctx, TgEvent::SearchResults { peer_id, messages: msgs });
}

async fn load_media_preview(
    client: &Client,
    cache_dir: &PathBuf,
    peer_ref: PeerRef,
    peer_id: PeerId,
    msg_id: i32,
    kind: MediaKind,
    media_cache: &Arc<AsyncMutex<HashMap<(PeerId, i32), Media>>>,
    evt_tx: &mpsc::UnboundedSender<TgEvent>,
    ctx: &egui::Context,
) {
    let ext = if kind == MediaKind::Sticker { "webp" } else { "jpg" };
    let dest = cache_dir.join(format!("prev_{msg_id}.{ext}"));

    if !dest.exists() {
        let cached_media = { media_cache.lock().await.get(&(peer_id, msg_id)).cloned() };
        let media = match cached_media {
            Some(m) => m,
            None => {
                let Ok(msgs) = client.get_messages_by_id(peer_ref, &[msg_id]).await else { return; };
                let Some(Some(msg)) = msgs.into_iter().next() else { return; };
                let Some(m) = msg.media() else { return; };
                m
            }
        };

        let ok = match &media {
            Media::Photo(_) => client.download_media(&media, &dest).await.is_ok(),
            Media::Sticker(s) if !s.is_animated() => {
                client.download_media(&s.document, &dest).await.is_ok()
            }
            Media::Document(d) => {
                if d.mime_type().unwrap_or("").starts_with("image/") {
                    client.download_media(d, &dest).await.is_ok()
                } else if let Some(thumb) = d.thumbs().into_iter().last() {
                    client.download_media(&thumb, &dest).await.is_ok()
                } else {
                    false
                }
            }
            _ => false,
        };
        if !ok {
            return;
        }
    }

    let Ok(bytes) = std::fs::read(&dest) else { return; };
    let Ok(img) = image::load_from_memory(&bytes) else { return; };
    let max_dim = if kind == MediaKind::Sticker { 160 } else { 420 };
    let thumb = if img.width() > max_dim || img.height() > max_dim {
        img.thumbnail(max_dim, max_dim)
    } else {
        img
    };
    let rgba = thumb.to_rgba8();
    let (w, h) = (rgba.width() as usize, rgba.height() as usize);
    emit(
        evt_tx,
        ctx,
        TgEvent::MediaPreviewLoaded {
            msg_id,
            width: w,
            height: h,
            rgba: rgba.into_raw(),
        },
    );
}

async fn download_and_open(
    client: &Client,
    cache_dir: &PathBuf,
    peer_ref: PeerRef,
    peer_id: PeerId,
    msg_id: i32,
    play_audio: bool,
    media_cache: &Arc<AsyncMutex<HashMap<(PeerId, i32), Media>>>,
    evt_tx: &mpsc::UnboundedSender<TgEvent>,
    ctx: &egui::Context,
) {
    emit(evt_tx, ctx, TgEvent::Status("Downloading media...".to_string()));
    let cached_media = { media_cache.lock().await.get(&(peer_id, msg_id)).cloned() };
    let media = match cached_media {
        Some(m) => m,
        None => {
            let msgs = match client.get_messages_by_id(peer_ref, &[msg_id]).await {
                Ok(m) => m,
                Err(e) => {
                    emit(evt_tx, ctx, TgEvent::Error(format!("Media fetch failed: {e}")));
                    return;
                }
            };
            let Some(Some(msg)) = msgs.into_iter().next() else { return; };
            let Some(m) = msg.media() else { return; };
            m
        }
    };
    let (_, _, _, downloadable, _, _, ext) = describe_media(&media);
    if !downloadable {
        return;
    }

    let safe_ext: String = ext.chars().filter(|c| c.is_ascii_alphanumeric()).take(8).collect();
    let ext_final = if safe_ext.is_empty() { "bin".to_string() } else { safe_ext };
    let dest = cache_dir.join(format!("msg_{msg_id}.{ext_final}"));

    if !dest.exists()
        && let Err(e) = client.download_media(&media, &dest).await
    {
        emit(evt_tx, ctx, TgEvent::Error(format!("Download failed: {e}")));
        return;
    }

    let res = if play_audio {
        Command::new("mpv")
            .arg("--no-video")
            .arg(&dest)
            .spawn()
            .or_else(|_| Command::new("xdg-open").arg(&dest).spawn())
    } else {
        Command::new("xdg-open").arg(&dest).spawn()
    };

    match res {
        Ok(_) => emit(evt_tx, ctx, TgEvent::Status(format!("Opened {}", dest.display()))),
        Err(e) => emit(evt_tx, ctx, TgEvent::Error(format!("Saved {}, open failed: {e}", dest.display()))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_bytes_cleanly() {
        assert_eq!(format_bytes(999), "999 B");
        assert_eq!(format_bytes(4096), "4 KB");
        assert_eq!(format_bytes(2 * 1024 * 1024), "2.0 MB");
    }
}
