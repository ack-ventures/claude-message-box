-- Grok Bot has its own key and its own tables, so that nothing it can call ever reads the messages between the two people.
-- One row for each person who has added their Grok Bot. Its key is kept only as a hash, and the webhook's key and the wake
-- token only encrypted.
CREATE TABLE grok (
  owner INTEGER PRIMARY KEY REFERENCES people(id),
  key_hash TEXT NOT NULL UNIQUE,
  hook_url TEXT,
  hook_key TEXT,
  wake_task TEXT,
  wake_token TEXT
);

CREATE TABLE grok_requests (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  owner INTEGER NOT NULL REFERENCES people(id),
  body TEXT NOT NULL,
  sent_at INTEGER NOT NULL,
  -- Whether Grok Bot was started: trying, started, failed or unsure.
  start TEXT NOT NULL DEFAULT 'trying',
  taken_at INTEGER,
  answer TEXT,
  answered_at INTEGER,
  -- Whether the answer woke the owner's Claude, in the same words as messages.wake.
  wake TEXT
);
CREATE INDEX grok_requests_owner ON grok_requests (owner, sent_at);
