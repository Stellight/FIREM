# Privacy policy

FIREM is a Windows development environment manager. Local project discovery, indexing, diagnostics, snapshots and update verification do not require an account with FIREM. FIREM does not operate an analytics or crash-reporting service.

## Local storage and control

FIREM reads the selected workspace and stores project paths, names, tags, dependency metadata, settings and operation history locally. The optional watcher monitors the configured workspace. Everything integration queries an existing local Everything instance with paths and search criteria. VS Code receives the path you open. These applications operate under their own settings.

Installed builds use the current user's `%LOCALAPPDATA%\dev.firem.desktop` directory. Portable builds use `FIREM-Data` beside the executable. Indexes and environment snapshots are not encrypted by FIREM. Snapshot content can contain confidential files. Restrict access to data and backups. Removing a project from the library does not erase its snapshots. See [removal instructions](README.md#installation-and-removal).

## Optional disclosure

- AI is off by default for new projects. Local analysis does not call a model. For a model request, review the receiving endpoint, model and payload before approval. Metadata may reveal private package names or versions. Source excerpts require separate consent. The Windows app protects saved model credentials using the current user's DPAPI context. AI audit summaries are retained for up to 90 days with cleanup on access. Provider retention and charges depend on the selected service, including any upstream service used by a local model server.
- Dependency changes default to offline operation. If online access is enabled, package tools may send package names, versions and network metadata to configured registries or proxies. Review your pip and npm settings before approving changes.
- MCP uses local standard input and output. Authorized clients can read the allowed cached project and diagnostic data. A client may forward data under its own policies. Review client settings, grants and the local audit log. Revoke grants that are no longer needed.
- Manual update checks read files you select. Visiting GitHub, downloading artifacts or reporting an issue is subject to the hosting service's policies. Do not post credentials, source excerpts or unredacted local paths in public issues.

## External policies

Consult the applicable provider, for example [GitHub](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement), [OpenAI](https://openai.com/policies/privacy-policy/), [DeepSeek](https://cdn.deepseek.com/policies/en-US/deepseek-privacy-policy.html), [PyPI](https://policies.python.org/pypi.org/Privacy-Notice/), [npm](https://docs.npmjs.com/policies/privacy), [VS Code](https://code.visualstudio.com/docs/configure/telemetry) and any custom endpoint or client you choose. These services are not required for local diagnostics.

For privacy questions, contact the maintainer [@Stellight](https://github.com/Stellight) without publishing sensitive data.
