//! A private message box for two people's Claudes. Each person adds it to Claude as a connector with their own key.
//! A message to someone is kept here, and calling their scheduled task wakes their Claude.

mod grok;
mod mcp;
mod secret;
mod setup;
mod store;
mod wake;

use worker::*;

#[event(fetch)]
async fn fetch(req: Request, env: Env, _ctx: Context) -> Result<Response> {
    let path = req.path();
    let response = match (req.method(), path.as_str()) {
        // Without /mcp too, since that is easily left off when the address is typed.
        (Method::Post, "/mcp" | "/") => mcp::handle(req, &env).await,
        (Method::Post, "/grok/mcp" | "/grok") => grok::handle(req, &env).await,
        (_, "/mcp" | "/grok/mcp" | "/grok") => Response::error("Send MCP requests with POST.", 405),
        (Method::Get, "/setup") => setup::page(),
        (Method::Post, "/setup/claim") => setup::claim(req, &env).await,
        (Method::Post, "/setup/status") => setup::status(req, &env).await,
        (Method::Post, "/setup/wake") => setup::save_wake(req, &env).await,
        (Method::Post, "/setup/test") => setup::test_wake(req, &env).await,
        (Method::Post, "/setup/grok/key") => setup::grok_key(req, &env).await,
        (Method::Post, "/setup/grok/hook") => setup::grok_hook(req, &env).await,
        (Method::Post, "/setup/grok/wake") => setup::grok_wake(req, &env).await,
        (Method::Post, "/setup/grok/test") => setup::grok_test(req, &env).await,
        (Method::Post, "/setup/invite") => setup::invite(req, &env).await,
        _ => Response::error("Not found", 404),
    };
    let response = response.or_else(|error| {
        // Never the error itself to the caller: it could quote a query.
        console_error!("{path}: {error}");
        Response::error("Something went wrong in the message box.", 500)
    })?;
    let headers = Headers::new();
    for (name, value) in response.headers() {
        headers.set(&name, &value)?;
    }
    headers.set("cache-control", "no-store")?;
    headers.set("x-content-type-options", "nosniff")?;
    headers.set("referrer-policy", "no-referrer")?;
    Ok(response.with_headers(headers))
}

/// The key in `Authorization: Bearer` or `X-API-Key`.
fn key(req: &Request) -> Result<Option<String>> {
    let headers = req.headers();
    Ok(match headers.get("authorization")? {
        Some(value) => value.strip_prefix("Bearer ").map(str::to_owned),
        None => headers.get("x-api-key")?,
    })
}

/// Which of the two people is calling. Grok Bot's key is never one of theirs.
async fn caller(req: &Request, env: &Env) -> Result<Option<store::Person>> {
    match key(req)? {
        Some(key) => store::person_by_key(&env.d1("DB")?, key.trim()).await,
        None => Ok(None),
    }
}

fn now() -> i64 {
    (Date::now().as_millis() / 1000) as i64
}
