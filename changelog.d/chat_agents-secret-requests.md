section: Added

- The built-in agent can ask for a secret with `request_secret`: you type it into a masked field on the computer or a paired phone, it goes only to the next command as an environment variable or a private temporary file, and it is masked in that command's output. The model, the transcript, checkpoints and logs never hold it.
- The built-in agent can pause with `wait_for_user` for a step only you can do, and continues when you confirm or reply.
