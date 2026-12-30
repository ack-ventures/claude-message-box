//! The page where someone gets their key, says how to wake their Claude, and invites the other person.

use crate::{caller, secret, store, wake};
use serde_json::{Value, json};
use worker::*;

const INVITE_DAYS: i64 = 3;

pub fn page() -> Result<Response> {
    let response = Response::from_html(include_str!("setup.html"))?;
    response.headers().set(
        "content-security-policy",
        concat!(
            "default-src 'none'; style-src 'unsafe-inline'; script-src 'sha256-",
            env!("SETUP_SCRIPT_HASH"),
            "'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'"
        ),
    )?;
    Ok(response)
}

fn no(status: u16, why: &str) -> Result<Response> {
    Ok(Response::from_json(&json!({ "error": why }))?.with_status(status))
}

async fn field(req: &mut Request, name: &str) -> String {
    let body: Value = req.json().await.unwrap_or_default();
    body[name].as_str().unwrap_or_default().trim().to_owned()
}

pub async fn claim(mut req: Request, env: &Env) -> Result<Response> {
    let invite = field(&mut req, "invite").await;
    let key = secret::new("mbx_");
    match store::claim(&env.d1("DB")?, &invite, secret::hash(&key)).await? {
        Some(_) => Response::from_json(&json!({ "key": key })),
        None => no(
            403,
            "This invite has been used or has run out. Ask for a new one.",
        ),
    }
}

pub async fn status(req: Request, env: &Env) -> Result<Response> {
    let Some(me) = caller(&req, env).await? else {
        return no(401, "That key isn't right.");
    };
    let db = env.d1("DB")?;
    let other = store::other(&db, &me).await?;
    Response::from_json(&json!({
        "name": me.name,
        "wake": me.wake_task.is_some() && me.wake_token.is_some(),
        "other": other.name,
        "other_joined": store::has_key(&db, &other).await?,
    }))
}

pub async fn save_wake(mut req: Request, env: &Env) -> Result<Response> {
    let Some(me) = caller(&req, env).await? else {
        return no(401, "That key isn't right.");
    };
    let body: Value = req.json().await.unwrap_or_default();
    let address = body["address"].as_str().unwrap_or_default();
    let token = body["token"].as_str().unwrap_or_default().trim();
    let Some(task) = wake::task_id(address) else {
        return no(
            400,
            "That isn't a scheduled task's address. It starts with https://api.anthropic.com/ and ends with /fire.",
        );
    };
    if !wake::is_token(token) {
        return no(
            400,
            "That isn't a scheduled task's token. It starts with sk-ant-.",
        );
    }
    let sealed = secret::seal(&env.secret("WAKE_KEY")?.to_string(), token)
        .ok_or_else(|| Error::RustError("WAKE_KEY is not 32 bytes in base64".into()))?;
    store::save_wake(&env.d1("DB")?, &me, task, &sealed).await?;
    Response::from_json(&json!({ "saved": true }))
}

pub async fn test_wake(req: Request, env: &Env) -> Result<Response> {
    let Some(me) = caller(&req, env).await? else {
        return no(401, "That key isn't right.");
    };
    let text = "Test from the message box setup page. Waking works. There is nothing to answer.";
    Response::from_json(&json!({ "outcome": wake::call(env, &me, text).await.as_str() }))
}

pub async fn invite(req: Request, env: &Env) -> Result<Response> {
    let Some(me) = caller(&req, env).await? else {
        return no(401, "That key isn't right.");
    };
    let db = env.d1("DB")?;
    let other = store::other(&db, &me).await?;
    let code = secret::new("");
    if !store::invite(&db, &other, &code, INVITE_DAYS).await? {
        return no(409, &format!("{} already has a key.", other.name));
    }
    // After the #, so that it never reaches a server's logs.
    let origin = req.url()?.origin().ascii_serialization();
    Response::from_json(&json!({ "link": format!("{origin}/setup#{code}"), "days": INVITE_DAYS }))
}
