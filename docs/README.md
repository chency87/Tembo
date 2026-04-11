# Docs

This folder contains Tembo's mdBook source and the short architecture/status note in `plans/`.

Canonical references:

- [README.md](/workspaces/tembo/README.md): canonical quickstart and live CLI surface
- [docs/src/](./src): mdBook chapters
- [docs/plans/tembo_srd.md](/workspaces/tembo/docs/plans/tembo_srd.md): current architecture and deferred work

Build from the repository root:

```bash
mdbook build docs
```

Or from the `docs/` directory:

```bash
cd docs
mdbook build
```

Serve from the repository root:

```bash
mdbook serve docs --hostname 0.0.0.0 --port 3001
```

Or from the `docs/` directory:

```bash
cd docs
mdbook serve --hostname 0.0.0.0 --port 3001
```

Treat `docs/book/` as generated build output, not maintained source.
