# The project that messages arrive in

Each person has a Claude project for these messages, and one scheduled task in it that the box calls. The setup page gives
the words to set up both, with the names filled in: they are in `src/setup.html`.

- The task has no schedule and fires into the project's main chat session. Each call still starts a session of its own,
  and what it posts lands in the project chat. A task set to start a new session each time puts it in a thread instead.
- The text of a call arrives as a second message just after the task's prompt, so the prompt says to wait for it.
- Passing a message on to Duet is an extra that may not work. By then the message has already reached the project.
