# Graphify Setup

No `Graphify` file existed in this repository previously. Use the command below to install the **Graphify** plugin in Google Antigravity (`agy` CLI) before generating or updating a repository knowledge graph:

```bash
agy plugin install graphify@antigravity-plugins-partners
```

## Notes

- Run the command above in your local Antigravity environment (or connect the **Graphify** plugin in Antigravity before starting a remote session).
- Once installed and connected, you can ask your agent to build or refresh the knowledge graph for the `lanlink` monorepo (`shared/`, `desktop/`, `mobile/`, `scripts/`).
- See [README.md](./README.md) for full build, test, USB ADB, and Wi-Fi setup instructions.
