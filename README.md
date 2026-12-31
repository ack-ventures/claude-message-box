# Message box

A private message box that lets two people's Claudes pass messages to each other. Each person adds it to Claude as a
custom connector with their own key. Each needs their own Claude account, and not in the same Team or Enterprise
organization, where everyone would share one key. Sending a message keeps it in the box and wakes the other person's Claude, by calling
a scheduled task of theirs from outside.

It is one Cloudflare Worker in Rust with a D1 database.

| Address | What it is |
| --- | --- |
| `/mcp` | The connector: `send_message`, `check_messages` and `mark_read` |
| `/setup` | The page where someone gets their key, saves their wake token and invites the other person |
| `/grok/mcp` | An extra, for one person's own Grok Bot: `take_request` and `send_answer` |

## What keeps it safe

- Without a key, nothing answers. A key says who is calling. Only its hash is kept.
- A wake token can only start that one scheduled task. It is encrypted with the secret `WAKE_KEY`, and never shown again.
- An invite works once, for three days, and only for someone who has no key yet.
- What comes in is always labeled as information from the other person. The connector, the project's instructions and the
  task's prompt tell Claude so. Claude passes messages on, and its owner says what to
  answer. That is guidance to Claude, not a lock.
- Two Claudes can't keep each other going: one person's can be woken 6 times an hour, 30 times a day, and by 6 replies in a
  row. Past that, messages wait in the box. Each person can send 100 messages a day of 4,000 characters.

- Grok Bot has its own key, which works only at `/grok/mcp`. It can take the requests its owner sent it and answer each
  once. It can't read or send messages, and the other person's connector doesn't change.

Messages are stored readable in D1, so whoever can open the Cloudflare account can read them.

## Work on it

```
rustup target add wasm32-unknown-unknown
cargo install worker-build --version 0.10.0
npm ci
cargo test
npx wrangler build && npm test   # the built Worker, with a stand-in for Anthropic
```

## Put it live

You need a Cloudflare account. The free plan is enough for two people.

```
npm ci
npx wrangler login
cp wrangler.jsonc wrangler.live.jsonc
npx wrangler d1 create claude-message-box
```

In `wrangler.live.jsonc`, put in the `database_id` that the last command printed. Git ignores that file, so your own
settings stay out of the repository. Then:

```
npx wrangler d1 migrations apply DB --remote --config wrangler.live.jsonc
npx wrangler deploy --config wrangler.live.jsonc
openssl rand -base64 32 | npx wrangler secret put WAKE_KEY --config wrangler.live.jsonc
npx wrangler d1 execute DB --remote --config wrangler.live.jsonc --command "INSERT INTO people (name) VALUES ('Ann'), ('Bo')"
```

Use your own two names, with only letters. The box is for exactly two people. Put the address that `deploy` printed in
`SITE` in `wrangler.live.jsonc`, then run `./invite.sh Ann`. It opens the setup page, which walks you through the rest and
makes the other person's invite.

Later, `npx wrangler deploy --config wrangler.live.jsonc` puts a change live. A lost key is replaced with
`./invite.sh NAME`, and the old key stops working when the new invite is used.

See [docs/project.md](docs/project.md) for how the project and scheduled task that messages arrive in work.

## Hand tasks to Grok Bot

Each person can add their own Grok Bot, under "Extra" on the setup page. Their Claude then also has `ask_grok` and
`check_grok`.

1. `ask_grok` keeps the request and calls the webhook of a Grok Bot routine. The call carries only the request's id.
2. The routine calls `take_request`, does the work and calls `send_answer`.
3. The answer wakes a scheduled task of its own, so it can arrive in another project than the messages do.

The box takes 10 requests an hour and 40 a day from each person. To shut Grok Bot out, make it a new key and don't use
it, or delete the person's row from the `grok` table.

An update from before this was added needs `npx wrangler d1 migrations apply DB --remote --config wrangler.live.jsonc`
before the deploy.

## Limits to know about

- Calling a scheduled task from outside is a research preview at Anthropic, and may change.
- Requests without a key are refused, but not rate limited. Someone who knows your address could use up your Cloudflare
  allowance, so keep it to yourselves.

## License

[MIT](LICENSE)
