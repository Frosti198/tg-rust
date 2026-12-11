use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;

use chrono::{DateTime, Local};
use eframe::egui;
use grammers_client::media::Media;
use grammers_client::message::{InputMessage, Message};
use grammers_client::update::Update;
use grammers_client::{Client, SignInError, tl};
use grammers_mtsender::{SenderPool, UpdatesConfiguration};
use grammers_session::types::{PeerId, PeerKind, PeerRef};
use tokio::sync::mpsc;

use crate::config::Config;
use crate::session::JsonFileSession;

pub const MAX_DIALOGS: usize = 80;
pub const PAGE_SIZE: usize = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatKind {
    User,
    Group,
    Channel,
}

#[derive(Debug, Clone)]
pub struct DialogItem {
    pub peer_id: PeerId,
    pub peer_ref: PeerRef,
    pub title: String,
    pub kind: ChatKind,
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
    pub sender_color_seed: u64,
    pub outgoing: bool,
    pub text: String,
    pub time_str: String,
    pub timestamp: i64,
    pub reply_to_id: Option<i32>,
    pub media_label: Option<String>,
    pub is_photo: bool,
    pub has_downloadable_media: bool,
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
    LoadOlder {
        peer_ref: PeerRef,
        peer_id: PeerId,
        offset_id: i32,
    },
    SendMessage {
        peer_ref: PeerRef,
        peer_id: PeerId,
        text: String,
        reply_to: Option<i32>,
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
    LoadPhotoPreview {
        peer_ref: PeerRef,
        msg_id: i32,
    },
    DownloadAndOpenMedia {
        peer_ref: PeerRef,
        msg_id: i32,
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
    HistoryLoaded {
        peer_id: PeerId,
        messages: Vec<ChatMessage>,
        prepend: bool,
    },
    IncomingMessage(ChatMessage),
    EditedMessage(ChatMessage),
    DeletedMessages {
        peer_id: Option<PeerId>,
        ids: Vec<i32>,
    },
    PhotoLoaded {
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

fn describe_media(media: &Media) -> (String, bool, bool, String) {
    match media {
        Media::Photo(p) => {
            let sz = p.size().map(format_bytes).unwrap_or_default();
            let label = if sz.is_empty() {
                "Photo".to_string()
            } else {
                format!("Photo ({sz})")
            };
            (label, true, true, "jpg".to_string())
        }
        Media::Document(d) => {
            let name = d.name().unwrap_or("file");
            let sz = d.size().map(format_bytes).unwrap_or_default();
            let ext = name
                .rsplit_once('.')
                .map(|(_, e)| e.to_string())
                .or_else(|| {
                    d.mime_type()
                        .and_then(|m| m.split_once('/'))
                        .map(|(_, sub)| sub.to_string())
                })
                .unwrap_or_else(|| "bin".to_string());
            let label = if let Some(dur) = d.duration() {
                let secs = dur as u64;
                format!("Media: {} ({}:{:02}, {sz})", name, secs / 60, secs % 60)
            } else if sz.is_empty() {
                format!("File: {name}")
            } else {
                format!("File: {name} ({sz})")
            };
            (label, false, true, ext)
        }
        Media::Sticker(s) => (
            format!("Sticker {}", s.emoji()),
            false,
            false,
            "webp".to_string(),
        ),
        Media::Contact(c) => (
            format!("Contact: {}", c.first_name()),
            false,
            false,
            String::new(),
        ),
        Media::Poll(_) => ("Poll".to_string(), false, false, String::new()),
        Media::Geo(_) | Media::GeoLive(_) => ("Location".to_string(), false, false, String::new()),
        Media::Dice(d) => (
            format!("Dice {} = {}", d.emoji(), d.value()),
            false,
            false,
            String::new(),
        ),
        Media::Venue(v) => (
            format!("Venue: {}", v.title()),
            false,
            false,
            String::new(),
        ),
        Media::WebPage(_) => ("Link preview".to_string(), false, false, String::new()),
        _ => ("Attachment".to_string(), false, false, String::new()),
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

    let (media_label, is_photo, has_downloadable_media) = match msg.media() {
        Some(ref m) => {
            let (lbl, is_ph, dl, _) = describe_media(m);
            (Some(lbl), is_ph, dl)
        }
        None => (None, false, false),
    };

    ChatMessage {
        id: msg.id(),
        peer_id: msg.peer_id(),
        sender,
        sender_color_seed: seed,
        outgoing,
        text: msg.text().to_string(),
        time_str: format_time(ts),
        timestamp: ts,
        reply_to_id: msg.reply_to_message_id(),
        media_label,
        is_photo,
        has_downloadable_media,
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

    // Step 1: In-window authentication if not authorized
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
                        Err(e) => {
                            emit(&evt_tx, &ctx, TgEvent::AuthError(format!("Phone error: {e}")));
                        }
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
                        Err(e) => {
                            emit(&evt_tx, &ctx, TgEvent::AuthError(format!("Code error: {e}")));
                        }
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
                            emit(
                                &evt_tx,
                                &ctx,
                                TgEvent::AuthError(format!("2FA password failed: {e}")),
                            );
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
            if n.trim().is_empty() {
                "You".to_string()
            } else {
                n
            }
        }
        Err(e) => {
            emit(&evt_tx, &ctx, TgEvent::Error(format!("get_me failed: {e}")));
            handle.quit();
            let _ = pool_task.await;
            return;
        }
    };
    emit(
        &evt_tx,
        &ctx,
        TgEvent::Connected {
            me_name: me_name.clone(),
        },
    );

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
                        load_history(&client, peer_ref, peer_id, None, &me_name, &evt_tx, &ctx).await;
                        let _ = client.mark_as_read(peer_ref).await;
                    }
                    TgCmd::LoadOlder { peer_ref, peer_id, offset_id } => {
                        load_history(&client, peer_ref, peer_id, Some(offset_id), &me_name, &evt_tx, &ctx).await;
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
                    TgCmd::EditMessage { peer_ref, peer_id, msg_id, text } => {
                        match client.edit_message(peer_ref, msg_id, InputMessage::new().text(text.clone())).await {
                            Ok(()) => {
                                let edited = ChatMessage {
                                    id: msg_id,
                                    peer_id,
                                    sender: me_name.clone(),
                                    sender_color_seed: 0,
                                    outgoing: true,
                                    text,
                                    time_str: format_time(Local::now().timestamp()),
                                    timestamp: Local::now().timestamp(),
                                    reply_to_id: None,
                                    media_label: None,
                                    is_photo: false,
                                    has_downloadable_media: false,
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
                    TgCmd::LoadPhotoPreview { peer_ref, msg_id } => {
                        load_photo_preview(&client, &cfg.media_cache_dir, peer_ref, msg_id, &evt_tx, &ctx).await;
                    }
                    TgCmd::DownloadAndOpenMedia { peer_ref, msg_id } => {
                        download_and_open(&client, &cfg.media_cache_dir, peer_ref, msg_id, &evt_tx, &ctx).await;
                    }
                    _ => {}
                }
            }
            upd = update_stream.next() => {
                match upd {
                    Ok(Update::NewMessage(msg)) => {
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
                                .arg("-a")
                                .arg("tg-gui")
                                .arg(&title)
                                .arg(&body)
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
                            describe_media(media).0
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

async fn load_history(
    client: &Client,
    peer_ref: PeerRef,
    peer_id: PeerId,
    offset_id: Option<i32>,
    me_name: &str,
    evt_tx: &mpsc::UnboundedSender<TgEvent>,
    ctx: &egui::Context,
) {
    let mut iter = client.iter_messages(peer_ref).limit(PAGE_SIZE);
    if let Some(oid) = offset_id {
        iter = iter.offset_id(oid);
    }

    let mut msgs = Vec::with_capacity(PAGE_SIZE);
    loop {
        match iter.next().await {
            Ok(Some(m)) => {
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
    msgs.reverse();
    emit(
        evt_tx,
        ctx,
        TgEvent::HistoryLoaded {
            peer_id,
            messages: msgs,
            prepend: offset_id.is_some(),
        },
    );
}

async fn load_photo_preview(
    client: &Client,
    cache_dir: &PathBuf,
    peer_ref: PeerRef,
    msg_id: i32,
    evt_tx: &mpsc::UnboundedSender<TgEvent>,
    ctx: &egui::Context,
) {
    let _ = std::fs::create_dir_all(cache_dir);
    let dest = cache_dir.join(format!("msg_{msg_id}.jpg"));

    if !dest.exists() {
        let Ok(msgs) = client.get_messages_by_id(peer_ref, &[msg_id]).await else {
            return;
        };
        let Some(Some(msg)) = msgs.into_iter().next() else {
            return;
        };
        let Some(media) = msg.media() else {
            return;
        };
        if client.download_media(&media, &dest).await.is_err() {
            return;
        }
    }

    let Ok(bytes) = std::fs::read(&dest) else {
        return;
    };
    let Ok(img) = image::load_from_memory(&bytes) else {
        return;
    };
    let thumb = if img.width() > 360 || img.height() > 360 {
        img.thumbnail(360, 360)
    } else {
        img
    };
    let rgba = thumb.to_rgba8();
    let (w, h) = (rgba.width() as usize, rgba.height() as usize);
    emit(
        evt_tx,
        ctx,
        TgEvent::PhotoLoaded {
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
    msg_id: i32,
    evt_tx: &mpsc::UnboundedSender<TgEvent>,
    ctx: &egui::Context,
) {
    emit(evt_tx, ctx, TgEvent::Status("Downloading media...".to_string()));
    let msgs = match client.get_messages_by_id(peer_ref, &[msg_id]).await {
        Ok(m) => m,
        Err(e) => {
            emit(evt_tx, ctx, TgEvent::Error(format!("Media fetch failed: {e}")));
            return;
        }
    };
    let Some(Some(msg)) = msgs.into_iter().next() else {
        return;
    };
    let Some(media) = msg.media() else {
        return;
    };
    let (_, _, downloadable, ext) = describe_media(&media);
    if !downloadable {
        return;
    }

    let _ = std::fs::create_dir_all(cache_dir);
    let safe_ext: String = ext
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(8)
        .collect();
    let ext_final = if safe_ext.is_empty() {
        "bin".to_string()
    } else {
        safe_ext
    };
    let dest = cache_dir.join(format!("msg_{msg_id}.{ext_final}"));

    if !dest.exists()
        && let Err(e) = client.download_media(&media, &dest).await
    {
        emit(evt_tx, ctx, TgEvent::Error(format!("Download failed: {e}")));
        return;
    }

    match Command::new("xdg-open").arg(&dest).spawn() {
        Ok(_) => emit(
            evt_tx,
            ctx,
            TgEvent::Status(format!("Opened {}", dest.display())),
        ),
        Err(e) => emit(
            evt_tx,
            ctx,
            TgEvent::Error(format!("Saved {}, xdg-open failed: {e}", dest.display())),
        ),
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
