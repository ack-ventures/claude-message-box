//! What is kept in D1.

use crate::{
    now,
    wake::{Outcome, WAKES_IN_A_ROW, WAKES_PER_DAY, WAKES_PER_HOUR},
};
use serde::{Deserialize, de::DeserializeOwned};
use worker::{D1Database, Error, Result, wasm_bindgen::JsValue};

pub const LONGEST: usize = 4000;
pub const MESSAGES_PER_DAY: i64 = 100;
const PAGE: i64 = 20;
const HOUR: i64 = 3600;
const DAY: i64 = 24 * HOUR;

#[derive(Deserialize)]
pub struct Person {
    pub id: i64,
    pub name: String,
    pub wake_task: Option<String>,
    pub wake_token: Option<String>,
}

#[derive(Deserialize)]
pub struct Message {
    pub id: i64,
    pub sender: i64,
    pub sender_name: String,
    pub kind: String,
    pub body: String,
    pub reply_to: Option<i64>,
    pub sent_at: i64,
    pub read_at: Option<i64>,
    pub wake: Option<String>,
}

pub enum Sent {
    New(i64),
    Repeat(i64, bool),
    TooMany,
}

/// D1 takes numbers as doubles, not as BigInt.
pub fn n(value: i64) -> JsValue {
    JsValue::from_f64(value as f64)
}

pub async fn first<T: DeserializeOwned>(
    db: &D1Database,
    sql: &str,
    values: &[JsValue],
) -> Result<Option<T>> {
    db.prepare(sql).bind(values)?.first(None).await
}

#[derive(Deserialize)]
pub struct Id {
    pub id: i64,
}

#[derive(Deserialize)]
struct Earlier {
    id: i64,
    wake: Option<String>,
}

#[derive(Deserialize)]
struct Count {
    count: i64,
}

const PERSON: &str = "id, name, wake_task, wake_token";

pub async fn person_by_key(db: &D1Database, key: &str) -> Result<Option<Person>> {
    let hash = crate::secret::hash(key);
    first(
        db,
        &format!("SELECT {PERSON} FROM people WHERE key_hash = ?1"),
        &[hash.into()],
    )
    .await
}

/// The box is for two people, so whoever isn't one is the other.
pub async fn other(db: &D1Database, me: &Person) -> Result<Person> {
    first(
        db,
        &format!("SELECT {PERSON} FROM people WHERE id <> ?1 ORDER BY id LIMIT 1"),
        &[n(me.id)],
    )
    .await?
    .ok_or_else(|| Error::RustError("there is nobody else in the box".into()))
}

/// Uses up an invite. A new key takes the place of an old one.
pub async fn claim(db: &D1Database, invite: &str, key_hash: String) -> Result<Option<Person>> {
    first(
        db,
        &format!(
            "UPDATE people SET key_hash = ?1, invite_hash = NULL, invite_expires = NULL
             WHERE invite_hash = ?2 AND invite_expires > ?3 RETURNING {PERSON}"
        ),
        &[
            key_hash.into(),
            crate::secret::hash(invite).into(),
            n(now()),
        ],
    )
    .await
}

pub async fn has_key(db: &D1Database, person: &Person) -> Result<bool> {
    let row: Option<Id> = first(
        db,
        "SELECT id FROM people WHERE id = ?1 AND key_hash IS NOT NULL",
        &[n(person.id)],
    )
    .await?;
    Ok(row.is_some())
}

/// Only for someone without a key, so that one person's key can't be used to take over the other's place.
pub async fn invite(db: &D1Database, person: &Person, invite: &str, days: i64) -> Result<bool> {
    let row: Option<Id> = first(
        db,
        "UPDATE people SET invite_hash = ?1, invite_expires = ?2 WHERE id = ?3 AND key_hash IS NULL RETURNING id",
        &[crate::secret::hash(invite).into(), n(now() + days * DAY), n(person.id)],
    )
    .await?;
    Ok(row.is_some())
}

pub async fn save_wake(db: &D1Database, me: &Person, task: &str, sealed: &str) -> Result<()> {
    db.prepare("UPDATE people SET wake_task = ?1, wake_token = ?2 WHERE id = ?3")
        .bind(&[task.into(), sealed.into(), n(me.id)])?
        .run()
        .await?;
    Ok(())
}

/// Keeps a message. The same words again within ten minutes are taken for a retry.
pub async fn send(
    db: &D1Database,
    me: &Person,
    to: &Person,
    kind: &str,
    body: &str,
    reply_to: Option<i64>,
) -> Result<Sent> {
    let now = now();
    let repeat: Option<Earlier> = first(
        db,
        "SELECT id, wake FROM messages WHERE sender = ?1 AND body = ?2 AND reply_to IS ?3 AND sent_at > ?4",
        &[n(me.id), body.into(), reply_to.map_or(JsValue::NULL, n), n(now - 600)],
    )
    .await?;
    if let Some(repeat) = repeat {
        return Ok(Sent::Repeat(
            repeat.id,
            repeat.wake.as_deref() == Some("woken"),
        ));
    }
    let new: Option<Id> = first(
        db,
        "INSERT INTO messages (sender, recipient, kind, body, reply_to, depth, sent_at)
         SELECT ?1, ?2, ?3, ?4, ?5, COALESCE((SELECT depth + 1 FROM messages WHERE id = ?5), 0), ?6
         WHERE (SELECT COUNT(*) FROM messages WHERE sender = ?1 AND sent_at > ?7) < ?8
         RETURNING id",
        &[
            n(me.id),
            n(to.id),
            kind.into(),
            body.into(),
            reply_to.map_or(JsValue::NULL, n),
            n(now),
            n(now - DAY),
            n(MESSAGES_PER_DAY),
        ],
    )
    .await?;
    let Some(new) = new else {
        return Ok(Sent::TooMany);
    };
    if let Some(reply_to) = reply_to {
        mark_read(db, me, &[reply_to]).await?;
    }
    Ok(Sent::New(new.id))
}

/// Counts this message as a wake if the limits leave room, in one statement, so that two at once can't both take the last.
pub async fn reserve_wake(db: &D1Database, message: i64, to: &Person) -> Result<bool> {
    let now = now();
    let row: Option<Id> = first(
        db,
        "UPDATE messages SET wake = 'trying' WHERE id = ?1 AND depth < ?2
           AND (SELECT COUNT(*) FROM messages WHERE recipient = ?3 AND wake IN ('trying', 'woken', 'unsure') AND sent_at > ?4) < ?5
           AND (SELECT COUNT(*) FROM messages WHERE recipient = ?3 AND wake IN ('trying', 'woken', 'unsure') AND sent_at > ?6) < ?7
         RETURNING id",
        &[
            n(message),
            n(WAKES_IN_A_ROW),
            n(to.id),
            n(now - HOUR),
            n(WAKES_PER_HOUR),
            n(now - DAY),
            n(WAKES_PER_DAY),
        ],
    )
    .await?;
    Ok(row.is_some())
}

pub async fn set_wake(db: &D1Database, message: i64, outcome: Outcome) -> Result<()> {
    db.prepare("UPDATE messages SET wake = ?1 WHERE id = ?2")
        .bind(&[outcome.as_str().into(), n(message)])?
        .run()
        .await?;
    Ok(())
}

/// A message that `me` received, to reply to.
pub async fn received(db: &D1Database, me: &Person, id: i64) -> Result<bool> {
    let row: Option<Id> = first(
        db,
        "SELECT id FROM messages WHERE id = ?1 AND recipient = ?2",
        &[n(id), n(me.id)],
    )
    .await?;
    Ok(row.is_some())
}

const MESSAGE: &str = "SELECT m.id, m.sender, p.name AS sender_name, m.kind, m.body, m.reply_to, m.sent_at, m.read_at, m.wake
     FROM messages m JOIN people p ON p.id = m.sender";

pub async fn unread(db: &D1Database, me: &Person) -> Result<(Vec<Message>, i64)> {
    let messages = db
        .prepare(format!(
            "{MESSAGE} WHERE m.recipient = ?1 AND m.read_at IS NULL ORDER BY m.id LIMIT ?2"
        ))
        .bind(&[n(me.id), n(PAGE)])?
        .all()
        .await?
        .results()?;
    let count: Option<Count> = first(
        db,
        "SELECT COUNT(*) AS count FROM messages WHERE recipient = ?1 AND read_at IS NULL",
        &[n(me.id)],
    )
    .await?;
    Ok((messages, count.map_or(0, |row| row.count)))
}

/// The latest messages both ways, oldest first, those before `before` if it is given.
pub async fn recent(db: &D1Database, me: &Person, before: Option<i64>) -> Result<Vec<Message>> {
    let mut messages: Vec<Message> = db
        .prepare(format!(
            "{MESSAGE} WHERE (m.recipient = ?1 OR m.sender = ?1) AND (?2 IS NULL OR m.id < ?2) ORDER BY m.id DESC LIMIT ?3"
        ))
        .bind(&[n(me.id), before.map_or(JsValue::NULL, n), n(PAGE)])?
        .all()
        .await?
        .results()?;
    messages.reverse();
    Ok(messages)
}

pub async fn mark_read(db: &D1Database, me: &Person, ids: &[i64]) -> Result<usize> {
    let ids = serde_json::to_string(ids).map_err(|error| Error::RustError(error.to_string()))?;
    let rows: Vec<Id> = db
        .prepare(
            "UPDATE messages SET read_at = ?1
             WHERE recipient = ?2 AND read_at IS NULL AND id IN (SELECT value FROM json_each(?3)) RETURNING id",
        )
        .bind(&[n(now()), n(me.id), ids.into()])?
        .all()
        .await?
        .results()?;
    Ok(rows.len())
}
