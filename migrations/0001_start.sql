-- One row for each person. Keys and invite codes are kept only as SHA-256 hashes, and a wake token only encrypted.
CREATE TABLE people (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL UNIQUE,
  key_hash TEXT UNIQUE,
  invite_hash TEXT UNIQUE,
  invite_expires INTEGER,
  wake_task TEXT,
  wake_token TEXT
);

CREATE TABLE messages (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  sender INTEGER NOT NULL REFERENCES people(id),
  recipient INTEGER NOT NULL REFERENCES people(id),
  kind TEXT NOT NULL CHECK (kind IN ('message', 'question')),
  body TEXT NOT NULL,
  reply_to INTEGER REFERENCES messages(id),
  depth INTEGER NOT NULL DEFAULT 0,
  sent_at INTEGER NOT NULL,
  read_at INTEGER,
  -- trying, woken, limit, failed, unsure or not_set_up. NULL only until the first of these is set.
  wake TEXT
);
CREATE INDEX messages_inbox ON messages (recipient, read_at, id);
CREATE INDEX messages_recent ON messages (sender, sent_at);
