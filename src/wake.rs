//! Waking someone's Claude by calling their scheduled task from outside.

use crate::{secret, store};
use futures_util::future::{Either, select};
use serde_json::json;
use std::time::Duration;
use worker::*;

/// The limits that keep two Claudes from waking each other all day. Past them a message is still kept, and waits.
pub const WAKES_PER_HOUR: i64 = 6;
pub const WAKES_PER_DAY: i64 = 30;
/// How many replies in a row may wake someone.
pub const WAKES_IN_A_ROW: i64 = 6;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Outcome {
    Woken,
    Limit,
    Failed,
    /// It may have gone through, so it counts as a wake.
    Unsure,
    NotSetUp,
}

impl Outcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Woken => "woken",
            Self::Limit => "limit",
            Self::Failed => "failed",
            Self::Unsure => "unsure",
            Self::NotSetUp => "not_set_up",
        }
    }
}

/// The task's id, from the address that Claude shows next to the token, or from the id alone.
pub fn task_id(address: &str) -> Option<&str> {
    let address = address.trim();
    let id = match address.strip_prefix("https://api.anthropic.com/v1/claude_code/routines/") {
        Some(rest) => rest.strip_suffix("/fire")?,
        None => address,
    };
    let rest = id.strip_prefix("trig_")?;
    (rest.len() >= 8 && rest.len() <= 64 && rest.bytes().all(|b| b.is_ascii_alphanumeric()))
        .then_some(id)
}

/// Grok Bot's webhook address. Only its owner can save one. (This machine itself is for the tests.)
pub fn is_hook(address: &str) -> bool {
    Url::parse(address).is_ok_and(|url| {
        address.len() <= 1000
            && url.username().is_empty()
            && url.password().is_none()
            && (url.scheme() == "https" || url.host_str() == Some("127.0.0.1"))
    })
}

/// The webhook's key, from the key alone or from the whole header that Grok Bot also shows.
pub fn hook_key(pasted: &str) -> Option<&str> {
    let mut words = pasted
        .split_whitespace()
        .skip_while(|word| matches!(*word, "Authorization:" | "Bearer"));
    let key = words.next()?;
    (words.next().is_none() && key.len() <= 512 && key.is_ascii()).then_some(key)
}

/// Header values can't hold line breaks, and a token never has spaces.
pub fn is_token(token: &str) -> bool {
    token.starts_with("sk-ant-")
        && token.len() <= 512
        && token.bytes().all(|b| b.is_ascii_graphic())
}

pub async fn call(env: &Env, person: &store::Person, text: &str) -> Outcome {
    fire(env, &person.wake_task, &person.wake_token, text).await
}

pub async fn fire(
    env: &Env,
    task: &Option<String>,
    sealed: &Option<String>,
    text: &str,
) -> Outcome {
    let (Some(task), Some(sealed)) = (task, sealed) else {
        return Outcome::NotSetUp;
    };
    outcome(wake(env, task, sealed, text).await)
}

/// Starts Grok Bot's routine. A 200 means only that it started.
pub async fn start_grok(env: &Env, url: &str, sealed: &str, request: i64) -> Outcome {
    let started = async {
        post(
            url,
            bearer(env, sealed)?,
            json!({ "request_id": request, "context": format!("Message box request {request} is waiting.") }),
        )
        .await
    };
    outcome(started.await)
}

fn outcome(status: Result<u16>) -> Outcome {
    match status {
        Ok(200) => Outcome::Woken,
        Ok(429) => Outcome::Limit,
        Ok(status) => {
            console_error!("a wake was answered with {status}");
            if status >= 500 {
                Outcome::Unsure
            } else {
                Outcome::Failed
            }
        }
        Err(error) => {
            console_error!("a wake got no answer: {error}");
            Outcome::Unsure
        }
    }
}

fn bearer(env: &Env, sealed: &str) -> Result<Headers> {
    let token = secret::open(&env.secret("WAKE_KEY")?.to_string(), sealed)
        .ok_or_else(|| Error::RustError("the wake token could not be opened".into()))?;
    let headers = Headers::new();
    headers.set("authorization", &format!("Bearer {token}"))?;
    headers.set("content-type", "application/json")?;
    Ok(headers)
}

async fn wake(env: &Env, task: &str, sealed: &str, text: &str) -> Result<u16> {
    let headers = bearer(env, sealed)?;
    headers.set("anthropic-version", "2023-06-01")?;
    headers.set("anthropic-beta", "experimental-cc-routine-2026-04-01")?;
    let origin = env.var("WAKE_ORIGIN")?.to_string();
    let url = format!("{origin}/v1/claude_code/routines/{task}/fire");
    post(&url, headers, json!({ "text": text })).await
}

async fn post(url: &str, headers: Headers, body: serde_json::Value) -> Result<u16> {
    let mut init = RequestInit::new();
    init.with_method(Method::Post)
        .with_headers(headers)
        .with_redirect(RequestRedirect::Manual)
        .with_body(Some(body.to_string().into()));
    let request = Request::new_with_init(url, &init)?;
    // Left to run, a call that hangs would keep the sender waiting. It may still have gone through, so it isn't tried again.
    let call = Fetch::Request(request);
    let call = std::pin::pin!(call.send());
    let late = std::pin::pin!(Delay::from(Duration::from_secs(15)));
    match select(call, late).await {
        Either::Left((response, _)) => Ok(response?.status_code()),
        Either::Right(_) => Err(Error::RustError("no answer in 15 seconds".into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_task_is_named_by_its_address_or_its_id_and_nothing_else() {
        let id = "trig_01AAAAAAAAAAAAAAAAAAAAAA";
        let address = format!("https://api.anthropic.com/v1/claude_code/routines/{id}/fire");
        assert_eq!(task_id(&format!(" {address}\n")), Some(id));
        assert_eq!(task_id(id), Some(id));
        for wrong in [
            "",
            "trig_",
            "trig_../../messages",
            "https://example.com/v1/claude_code/routines/trig_01AAAAAAAAAAAAAAAAAAAAAA/fire",
            "https://api.anthropic.com/v1/claude_code/routines/trig_01AAAAAAAAAAAAAAAAAAAAAA/fire?x=1",
            "https://api.anthropic.com/v1/claude_code/routines/trig_01AAAAAAAAAAAAAAAAAAAAAA",
        ] {
            assert_eq!(task_id(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn a_webhook_is_an_https_address_and_its_key_can_come_with_its_header() {
        assert!(is_hook("https://example.com/webhook/1?a=b"));
        for wrong in [
            "",
            "nope",
            "http://example.com/",
            "https://a:b@example.com/",
        ] {
            assert!(!is_hook(wrong), "{wrong}");
        }
        for pasted in ["k-1", " k-1\n", "Bearer k-1", "Authorization: Bearer k-1"] {
            assert_eq!(hook_key(pasted), Some("k-1"));
        }
        for wrong in ["", "Bearer ", "a b", "a\r\nb: c"] {
            assert_eq!(hook_key(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn a_token_is_one_unbroken_word() {
        assert!(is_token("sk-ant-oat01-abc_DEF-123"));
        assert!(!is_token("sk-ant-oat01-abc\r\nx: y"));
        assert!(!is_token("sk-ant-oat01 abc"));
        assert!(!is_token("mbx_abc"));
    }
}
