use axum::{
    body::Bytes, extract::{Path, State}, Json
};
use tracing::debug;
use serde_json::{json, Value};
use tokio::{
    fs,
    io::{self, AsyncReadExt, BufWriter},
};
use uuid::Uuid;

use crate::{
    AVATARS_VAR, ApiError, ApiResult, AppState, api::errors::internal_and_log,
    auth::{PrideBadge, Token}, utils::{calculate_file_sha256, format_uuid}
};
use super::websocket::S2CMessage;

pub async fn user_info(
    Path(uuid): Path<Uuid>,
    State(state): State<AppState>,
) -> ApiResult<Json<Value>> {
    tracing::info!("Receiving profile information for {}", uuid);

    let formatted_uuid = format_uuid(&uuid);

    let avatar_file = format!("{}/{}.moon", *AVATARS_VAR, formatted_uuid);

    let userinfo = if let Some(info) = state.user_manager.get_by_uuid(&uuid) { info } else {
        return Err(ApiError::BadRequest) // NOTE: Not Found (404) shows badge
    };

    let mut user_info_response = json!({
        "uuid": &formatted_uuid,
        "rank": userinfo.rank,
        "equipped": [],
        "lastUsed": userinfo.last_used,
        "equippedBadges": &userinfo.equipped_badges,
        "version": userinfo.version,
        "banned": userinfo.banned
    });

    if fs::metadata(&avatar_file).await.is_ok() {
        if let Some(equipped) = user_info_response
            .get_mut("equipped")
            .and_then(Value::as_array_mut)
        {
            match calculate_file_sha256(&avatar_file) {
                Ok(hash) => equipped.push(json!({
                    "id": "avatar",
                    "owner": &formatted_uuid,
                    "hash": hash
                })),
                Err(_e) => {}
            }
        }
    }
    Ok(Json(user_info_response))
}

pub async fn download_avatar(Path(uuid): Path<Uuid>) -> ApiResult<Vec<u8>> {
    let uuid = format_uuid(&uuid);
    tracing::info!("Requesting an avatar: {}", uuid);
    let mut file = if let Ok(file) = fs::File::open(format!("{}/{}.moon", *AVATARS_VAR, uuid)).await {
        file
    } else {
        return Err(ApiError::NotFound)
    };
    let mut buffer = Vec::new();
    file.read_to_end(&mut buffer).await.map_err(internal_and_log)?;
    Ok(buffer)
}

pub async fn upload_avatar(
    Token(token): Token,
    State(state): State<AppState>,
    body: Bytes,
) -> ApiResult<String> {
    let request_data = body;

    if let Some(user_info) = state.user_manager.get(&token) {
        tracing::info!(
            "{} ({}) trying to upload an avatar",
            user_info.uuid,
            user_info.nickname
        );
        let avatar_file = format!("{}/{}.moon", *AVATARS_VAR, user_info.uuid);
        let mut file = BufWriter::new(fs::File::create(&avatar_file).await.map_err(internal_and_log)?);
        io::copy(&mut request_data.as_ref(), &mut file).await.map_err(internal_and_log)?;
    }
    Ok("ok".to_string())
}

pub async fn equip_avatar(Token(token): Token, State(state): State<AppState>) -> ApiResult<&'static str> {
    debug!("[API] S2C : Equip");
    let uuid = state.user_manager.get(&token).ok_or(ApiError::Unauthorized)?.uuid;
    send_event(&state, &uuid).await;
    Ok("ok")
}

pub async fn delete_avatar(Token(token): Token, State(state): State<AppState>) -> ApiResult<String> {
    if let Some(user_info) = state.user_manager.get(&token) {
        tracing::info!(
            "{} ({}) is trying to delete the avatar",
            user_info.uuid,
            user_info.nickname
        );
        let avatar_file = format!("{}/{}.moon", *AVATARS_VAR, user_info.uuid);
        fs::remove_file(avatar_file).await.map_err(internal_and_log)?;
        send_event(&state, &user_info.uuid).await;
    }
    Ok("ok".to_string())
}

/// Send "update userinfo" to player and his subscribers
pub async fn send_event(state: &AppState, uuid: &Uuid) {
    // To user subscribers
    if let Some(broadcast) = state.subscribes.get(uuid) {
        if broadcast.send(S2CMessage::Event(*uuid).into()).is_err() {
            debug!("[WebSocket] Failed to send Event! There is no one to send. UUID: {uuid}")
        };
    } else {
        debug!("[WebSocket] Failed to send Event! Can't find UUID: {uuid}")
    };
    // To user
    if let Some(session) = state.session.get(uuid) {
        if session.send(super::SessionMessage::Ping(S2CMessage::Event(*uuid).into())).await.is_err() {
            debug!("[WebSocket] Failed to send Event! WS doesn't connected? UUID: {uuid}")
        };
    } else {
        debug!("[WebSocket] Failed to send Event! Can't find UUID: {uuid}")
    };
}

pub async fn temp_badges(
    Token(token): Token,
    State(state): State<AppState>,
    body: String,
) -> ApiResult<String> {
    let index = {
        let s = body.trim();
        if s.is_empty() || s.eq_ignore_ascii_case("null") {
            None
        } else {
            s.parse::<usize>().ok()
        }
    };

    let (uid, mut badges) = {
        let Some(user) = state.user_manager.get(&token) else {
            return Ok("ok".to_string());
        };
        tracing::info!("{} ({}) trying to set badge", user.uuid, user.nickname);
        (user.uuid.clone(), user.equipped_badges.clone())
    };

    if let Some(index) = index {
        let badge = PrideBadge::from_index(index).ok_or(ApiError::BadRequest)?;
        let _ = badges.equip_pride(badge);
    } else {
        let _ = badges.unequip_pride();
    }

    state.user_manager.update_badges(&uid, badges);
    send_event(&state, &uid).await;

    Ok("ok".to_string())
}