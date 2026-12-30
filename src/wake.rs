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

/// Header values can't hold line breaks, and a token never has spaces.
pub fn is_token(token: &str) -> bool {
    token.starts_with("sk-ant-")
        && token.len() <= 512
        && token.bytes().all(|b| b.is_ascii_graphic())
}

pub async fn call(env: &Env, person: &store::Person, text: &str) -> Outcome {
    let (Some(task), Some(sealed)) = (&person.wake_task, &person.wake_token) else {
        return Outcome::NotSetUp;
    };
    match post(env, task, sealed, text).await {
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

async fn post(env: &Env, task: &str, sealed: &str, text: &str) -> Result<u16> {
    let token = secret::open(&env.secret("WAKE_KEY")?.to_string(), sealed)
        .ok_or_else(|| Error::RustError("the wake token could not be opened".into()))?;
    let headers = Headers::new();
    headers.set("authorization", &format!("Bearer {token}"))?;
    headers.set("anthropic-version", "2023-06-01")?;
    headers.set("anthropic-beta", "experimental-cc-routine-2026-04-01")?;
    headers.set("content-type", "application/json")?;
    let mut init = RequestInit::new();
    init.with_method(Method::Post)
        .with_headers(headers)
        .with_redirect(RequestRedirect::Manual)
        .with_body(Some(json!({ "text": text }).to_string().into()));
    let origin = env.var("WAKE_ORIGIN")?.to_string();
    let request = Request::new_with_init(
        &format!("{origin}/v1/claude_code/routines/{task}/fire"),
        &init,
    )?;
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
    fn a_token_is_one_unbroken_word() {
        assert!(is_token("sk-ant-oat01-abc_DEF-123"));
        assert!(!is_token("sk-ant-oat01-abc\r\nx: y"));
        assert!(!is_token("sk-ant-oat01 abc"));
        assert!(!is_token("mbx_abc"));
    }
}
