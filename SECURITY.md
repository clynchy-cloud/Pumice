# Security and privacy

## Reporting

Use [GitHub private vulnerability reporting](https://github.com/clynchy-cloud/Pumice/security/advisories/new) if enabled. If unavailable, request a private contact in a public issue without sensitive details. Include version, OS, engine type, impact and a minimal reproduction with synthetic inputs. Do not post API keys, conversations, local paths, model data or raw logs. Security fixes target the latest release.

## Trust boundaries

- Local files, exports, engine logs, backups and knowledge indexes may contain plaintext. Protect their directories with OS permissions. Windows Credential Manager holds endpoint API keys. Do not embed secrets in URLs, launch profiles or tool arguments.
- The app probes local services during setup. Selecting a remote endpoint sends requests there, including system instructions, memories, retrieved documents, tool results and attachments as applicable. Web tools and external integrations may contact additional services.
- The engine installer downloads only from five fixed GitHub repositories over HTTPS and checks the published SHA-256. The checksum comes from the same GitHub release, so it detects damaged files but not a compromised project.
- Treat model output and imported documents as untrusted. The app limits Markdown and isolates HTML previews. Do not rely on a preview to safely execute hostile code.
- Scope file tools to dedicated folders. Review proposed changes before approval. Python, terminal commands and external tool servers run with your user privileges and can access resources outside a workspace. Approvals are not an OS sandbox. **Full access** runs every tool set to **Always allow** without asking, including file changes, commands and MCP tools, so use it only with a trusted model and folder.
- Use trusted binaries and profiles. Do not expose unauthenticated local inference services to a network. Keep WebView2 and engine dependencies updated.
