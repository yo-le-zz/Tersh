# AI chat

Chat with an AI model from inside Tersh, and ask it about the server you are looking at.

## Set up (once)

  1. Enable the "AI chat" plugin (F6).
  2. Unlock the vault: Ctrl+P > "Unlock vault". The API key is stored encrypted in the plugin's private vault.
  3. Ctrl+P > "AI chat: Set up the AI provider". Choose:
       openai      OpenAI, and any compatible service (LM Studio, OpenRouter, ...). Change the base URL for those.
       anthropic   Claude models.
       ollama      a local model: no key needed, http://localhost:11434/v1 by default.
     Then the model name and the API key.

## Use

  Chat with the AI           a conversation. Empty line to end.
  Ask the AI about the active server
                             after you type "yes", Tersh sends a status report (load, memory, disks, failed services, recent errors, live metrics; never passwords or keys) and your question.
  Forget the current conversation

## Safety

The AI only suggests commands: nothing is ever executed for you. Run a suggestion yourself in the Admin shell, where destructive commands ask for confirmation. Remember that a cloud provider receives what you send; use ollama to keep everything on your machine.
