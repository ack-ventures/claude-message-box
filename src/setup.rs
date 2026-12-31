//! The page where someone gets their key, says how to wake their Claude, and invites the other person.

use crate::{caller, grok, secret, store, wake};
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
        "grok": grok::status(&db, &me).await?,
        "other": other.name,
        "other_joined": store::has_key(&db, &other).await?,
    }))
}

pub async fn save_wake(mut req: Request, env: &Env) -> Result<Response> {
    let Some(me) = caller(&req, env).await? else {
        return no(401, "That key isn't right.");
    };
    let body: Value = req.json().await.unwrap_or_default();
    match task_and_token(&body) {
        Ok((task, token)) => {
            store::save_wake(&env.d1("DB")?, &me, task, &seal(env, token)?).await?;
            Response::from_json(&json!({ "saved": true }))
        }
        Err(why) => no(400, why),
    }
}

fn task_and_token(body: &Value) -> std::result::Result<(&str, &str), &'static str> {
    let address = body["address"].as_str().unwrap_or_default();
    let token = body["token"].as_str().unwrap_or_default().trim();
    let task = wake::task_id(address).ok_or(
        "That isn't a scheduled task's address. It starts with https://api.anthropic.com/ and ends with /fire.",
    )?;
    if !wake::is_token(token) {
        return Err("That isn't a scheduled task's token. It starts with sk-ant-.");
    }
    Ok((task, token))
}

fn seal(env: &Env, plain: &str) -> Result<String> {
    secret::seal(&env.secret("WAKE_KEY")?.to_string(), plain)
        .ok_or_else(|| Error::RustError("WAKE_KEY is not 32 bytes in base64".into()))
}

/// Grok Bot's own key. A new one takes the place of an old one.
pub async fn grok_key(req: Request, env: &Env) -> Result<Response> {
    let Some(me) = caller(&req, env).await? else {
        return no(401, "That key isn't right.");
    };
    let key = secret::new("mbg_");
    grok::save_key(&env.d1("DB")?, &me, &secret::hash(&key)).await?;
    Response::from_json(&json!({ "key": key }))
}

const KEY_FIRST: &str = "Make Grok Bot's key first.";

pub async fn grok_hook(mut req: Request, env: &Env) -> Result<Response> {
    let Some(me) = caller(&req, env).await? else {
        return no(401, "That key isn't right.");
    };
    let body: Value = req.json().await.unwrap_or_default();
    let address = body["address"].as_str().unwrap_or_default().trim();
    if !wake::is_hook(address) {
        return no(
            400,
            "That isn't a webhook address. It starts with https://.",
        );
    }
    let Some(key) = wake::hook_key(body["token"].as_str().unwrap_or_default()) else {
        return no(
            400,
            "That isn't a webhook key. It is one word without spaces.",
        );
    };
    if !grok::save_hook(&env.d1("DB")?, &me, address, &seal(env, key)?).await? {
        return no(409, KEY_FIRST);
    }
    Response::from_json(&json!({ "saved": true }))
}

pub async fn grok_wake(mut req: Request, env: &Env) -> Result<Response> {
    let Some(me) = caller(&req, env).await? else {
        return no(401, "That key isn't right.");
    };
    let body: Value = req.json().await.unwrap_or_default();
    let (task, token) = match task_and_token(&body) {
        Ok(both) => both,
        Err(why) => return no(400, why),
    };
    if !grok::save_wake(&env.d1("DB")?, &me, task, &seal(env, token)?).await? {
        return no(409, KEY_FIRST);
    }
    Response::from_json(&json!({ "saved": true }))
}

/// A real request, so that it tries the whole way there and back.
pub async fn grok_test(req: Request, env: &Env) -> Result<Response> {
    let Some(me) = caller(&req, env).await? else {
        return no(401, "That key isn't right.");
    };
    let text = format!(
        "This is a test from the message box setup page, at {}. Do nothing else: just answer \"Grok Bot works\".",
        crate::mcp::time(crate::now())
    );
    match grok::ask(env, &me, &json!({ "text": text })).await? {
        Ok(asked) => Response::from_json(&asked),
        Err(why) => no(409, &why),
    }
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
