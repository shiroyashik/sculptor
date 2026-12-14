use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    sync::Arc,
};

use base64::prelude::*;
use chrono::prelude::*;
use notify::{Event, Watcher};
use ring::digest::{self, digest};
use tokio::io::AsyncReadExt;
use uuid::Uuid;

use crate::{
    UManager, api::figura::SessionMessage, auth::{EquippedBadges, Userinfo}, state::{AppState, BannedPlayer, Config},
};

pub async fn heartbeat_monitor(state: AppState) {
    let mut interval = tokio::time::interval(tokio::time::Duration::from_secs(30)); // Проверка каждые 30 сек
    loop {
        interval.tick().await;

        let timeout_secs = {
            let config = state.config.read().await;
            config.limitations.heartbeat_timeout
        };

        let now = tokio::time::Instant::now();
        let mut expired_users = Vec::new();

        // Ищем пользователей, которые давно не заходили в API
        for entry in state.heartbeat_timestamps.iter() {
            let uuid = entry.key();
            let last_seen = entry.value();

            if now.duration_since(*last_seen).as_secs() > timeout_secs {
                expired_users.push(*uuid);
            }
        }

        for uuid in expired_users {
            tracing::info!("User {} heartbeat timeout, closing session", uuid);
            if let Some(tx) = state.session.get(&uuid) {
                let _ = tx.send(crate::api::figura::SessionMessage::ReAuth).await;
            }
        }
    }
}

fn to_fixed(src: &[u8], out: &mut [u8]) {
    for (dst, &v) in out.iter_mut().zip(src) { 
        *dst = u8::from(v != 0);
    }
}

pub async fn apply_advanced_users(state: &AppState, config: &Config) -> Vec<String> {
    let mut names = Vec::with_capacity(config.advanced_users.len());
    for (uuid, userdata) in &config.advanced_users {
        let mut badges = EquippedBadges::default();
        to_fixed(&userdata.special, &mut badges.special);
        to_fixed(&userdata.pride, &mut badges.pride);
        names.push(userdata.username.clone());
        let userinfo = Userinfo {
            uuid: *uuid, nickname: userdata.username.clone(),
            banned: userdata.banned, equipped_badges: badges, ..Default::default()
        };
        state.user_manager.insert_user(*uuid, userinfo.clone());
        // overrides temp_badges
        state.user_manager.update_badges(uuid, badges);
        if userdata.banned {
            state.user_manager.ban(&userinfo);                
            if let Some(tx) = state.session.get(uuid) { let _ = tx.send(SessionMessage::Banned).await; }            
        } else {
            state.user_manager.unban(uuid);
        }
    }
    names
}

pub async fn update_advanced_users(state: AppState, path: PathBuf) {
    let (tx, mut rx) = tokio::sync::mpsc::channel::<notify::Result<Event>>(1);
    tx.send(Ok(notify::Event::default())).await.unwrap();
    let mut watcher = notify::PollWatcher::new(
        move |res| {
            tx.blocking_send(res).unwrap();
        },
        notify::Config::default(),
    )
    .unwrap();
    watcher
        .watch(&path, notify::RecursiveMode::NonRecursive)
        .unwrap();
    while rx.recv().await.is_some() {
        let new_config = Config::parse(path.clone());
        if *state.config.read().await == new_config { 
            continue; 
        }
        let names = apply_advanced_users(&state, &new_config).await;
        *state.config.write().await = new_config;
        tracing::info!(advanced_users = if names.is_empty() { String::from("-") } else { names.join(", ") },
            "Server configuration modification detected!");
    }
}

pub async fn update_bans_from_minecraft(
    folder: PathBuf,
    umanager: Arc<UManager>,
    sessions: Arc<
        dashmap::DashMap<Uuid, tokio::sync::mpsc::Sender<crate::api::figura::SessionMessage>>,
    >,
) {
    let path = folder.join("banned-players.json");
    let mut file = tokio::fs::File::open(path.clone())
        .await
        .expect("Access denied or banned-players.json doesn't exists!");
    let mut data = String::new();
    // vars end

    // initialize
    file.read_to_string(&mut data)
        .await
        .expect("cant read banned-players.json");
    let mut old_bans: Vec<BannedPlayer> =
        serde_json::from_str(&data).expect("cant parse banned-players.json");

    if !old_bans.is_empty() {
        let names: Vec<String> = old_bans.iter().map(|user| user.name.clone()).collect();
        tracing::info!("Banned players: {}", names.join(", "));
    }

    for player in &old_bans {
        umanager.ban(&player.clone().into());
        if let Some(tx) = sessions.get(&player.uuid) {
            let _ = tx.send(crate::api::figura::SessionMessage::Banned).await;
        }
    }

    let (tx, mut rx) = tokio::sync::mpsc::channel::<notify::Result<Event>>(1);
    let mut watcher = notify::PollWatcher::new(
        move |res| {
            tx.blocking_send(res).unwrap();
        },
        notify::Config::default(),
    )
    .unwrap();
    watcher
        .watch(&path, notify::RecursiveMode::NonRecursive)
        .unwrap();

    // old_bans
    while rx.recv().await.is_some() {
        let mut file = tokio::fs::File::open(path.clone())
            .await
            .expect("Access denied or file doesn't exists!");
        let mut data = String::new();
        file.read_to_string(&mut data)
            .await
            .expect("cant read banned-players.json");
        let new_bans: Vec<BannedPlayer> = if let Ok(res) = serde_json::from_str(&data) {
            res
        } else {
            tracing::error!("Error occured while parsing a banned-players.json");
            continue;
        };

        if new_bans != old_bans {
            tracing::info!("Minecraft ban list modification detected!");
            let unban: Vec<&BannedPlayer> = old_bans
                .iter()
                .filter(|user| !new_bans.contains(user))
                .collect();
            let mut unban_names = unban
                .iter()
                .map(|user| user.name.clone())
                .collect::<Vec<String>>()
                .join(", ");
            if !unban.is_empty() {
                for player in unban {
                    umanager.unban(&player.uuid);
                }
            } else {
                unban_names = String::from("-")
            };
            let ban: Vec<&BannedPlayer> = new_bans
                .iter()
                .filter(|user| !old_bans.contains(user))
                .collect();
            let mut ban_names = ban
                .iter()
                .map(|user| user.name.clone())
                .collect::<Vec<String>>()
                .join(", ");
            if !ban.is_empty() {
                for player in ban {
                    umanager.ban(&player.clone().into());
                    if let Some(tx) = sessions.get(&player.uuid) {
                        let _ = tx.send(crate::api::figura::SessionMessage::Banned).await;
                    }
                }
            } else {
                ban_names = String::from("-")
            };
            tracing::info!(
                "List of changes:\n    Banned: {ban_names}\n    Unbanned: {unban_names}"
            );
            // Write new to old for next iteration
            old_bans = new_bans;
        }
    }
}

pub fn format_uuid(uuid: &Uuid) -> String {
    // let uuid = Uuid::parse_str(&uuid)?; TODO: Вероятно format_uuid стоит убрать
    // .map_err(|_| tide::Error::from_str(StatusCode::InternalServerError, "Failed to parse UUID"))?;
    uuid.as_hyphenated().to_string()
}

pub fn calculate_file_sha256(file_path: &str) -> Result<String, std::io::Error> {
    // Read the file content
    let mut file = File::open(file_path)?;
    let mut content = Vec::new();
    file.read_to_end(&mut content)?;

    // Convert the content to base64
    let base64_content = BASE64_STANDARD.encode(&content);

    // Calculate the SHA-256 hash of the base64 string
    let binding = digest(&digest::SHA256, base64_content.as_bytes());
    let hash = binding.as_ref();

    // Convert the hash to a hexadecimal string
    let hex_hash = faster_hex::hex_string(hash);

    Ok(hex_hash)
}

pub fn get_log_file(folder: &str) -> String {
    let local_date = Local::now().format("%Y-%m-%d");
    let mut index: u16 = 0;
    loop {
        let file_name = format!("{local_date}.{:04}.log", index);
        let file_path = Path::new(folder).join(&file_name);
        if !Path::new(&file_path).exists() {
            return file_name;
        }
        index += 1;
    }
}

pub fn get_limit_as_bytes(limit: usize) -> usize {
    1024 + limit * 1024 // Adding additional 1 KB just for fun :)
}
