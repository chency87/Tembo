# Rendering And Diagnostics

Tembo's renderer transforms indexed Markdown content into a navigable web UI, while the diagnostics system reports issues found during indexing, querying, and rendering.

## Rendering

### Overview

The renderer consumes the indexed vault data (nodes, edges, assets) to produce a static website under `.tembo/site` by default. It focuses on Markdown-first rendering with support for wikilinks, backlinks, and customizable theming.

### Rendering Process

1. **Incremental Check**: Compare current index state against previously rendered output to determine which pages need regeneration

2. **Asset Collection**: Gather all referenced assets (images, CSS, etc.) that need copying to the output tree

3. **Asset Copying**: Copy assets to the output directory while maintaining vault-relative paths

4. **Page Generation**: For each Markdown note, render the content to HTML with:
   - Resolved wikilinks as internal links
   - Backlinks section showing incoming references
   - Navigation elements (breadcrumbs, TOC, site nav)
   - Theme styles and optional custom CSS

5. **Theme Application**: Apply the selected theme's layout template and styles to each page

### Rendering Features

**Path Mirroring**: Rendered HTML files mirror the vault structure:
- `notes/meeting.md` → `notes/meeting.html`
- `docs/api.md` → `docs/api.html`

**Wikilink Resolution**: Links are converted to proper HTML anchors:
- Resolved links become `<a href="target.html">`
- Broken links remain visible but emit diagnostics
- Ambiguous links are rendered with a visual indicator

**Asset Handling**:
- Referenced images are copied to the output tree
- Theme static assets (CSS, fonts) are included
- Custom CSS is layered after theme styles

**Navigation Elements**:
- Breadcrumbs showing folder hierarchy
- Table of contents from headings
- Backlinks showing which files reference the current page
- Site-wide navigation

### Incremental Rendering

Tembo tracks what changed since the last render:

- **Unchanged files**: Skipped (reuse previous output)
- **Changed files**: Re-rendered
- **Deleted files**: Output removed automatically
- **Backlink-dependent files**: Re-rendered when their backlinks change

This makes subsequent renders fast for large vaults.

## Themes

### Built-in Themes

Tembo ships with these built-in themes:

- **paper**: Clean, light-themed reading experience
- **midnight**: Dark theme for low-light environments
- **moss**: Nature-inspired green accent theme

### Vault-Local Themes

Create a custom theme at `.tembo/themes/<name>/`:

```
.tembo/themes/my-theme/
├── theme.toml          # Theme metadata
├── layouts/
│   └── page.html       # Page shell template
└── static/
    └── css/
        └── main.css    # Theme stylesheet
```

### Template Variables

Available in page templates:

| Variable | Description |
|----------|-------------|
| `page.title` | Page title from frontmatter |
| `page.body_html` | Rendered Markdown content |
| `page.breadcrumbs` | HTML breadcrumb navigation |
| `page.toc` | Table of contents HTML |
| `page.backlinks` | HTML list of incoming links |
| `page.site_nav` | Site-wide navigation HTML |
| `page.stylesheet_links_html` | Linked stylesheet tags |
| `site.title` | Site title from config |
| `site.base_url` | Base URL from config |
| `site.language` | Language code from config |
| `site.params` | Custom site parameters |

### Custom CSS

Override theme styles with custom CSS:

```bash
tembo render ./vault --css ./.tembo/site-overrides.css
```

The custom CSS is copied to `_tembo/custom.css` and linked after the theme stylesheet.

## Diagnostics

### Overview

Tembo emits structured diagnostics as JSON lines to stderr during indexing, rendering, and querying. Diagnostics help identify issues like broken links, malformed content, and integrity problems.

### Diagnostic Format

Each diagnostic is a JSON object:

```json
{
  "kind": "broken_link",
  "severity": "warning",
  "source": "notes/index.md",
  "target": "missing-file.md",
  "message": "Link target 'missing-file.md' does not exist"
}
```

### Diagnostic Kinds

| Kind | Severity | Description |
|------|----------|-------------|
| `broken_link` | warning | Wikilink target does not exist |
| `ambiguous_link` | warning | Multiple candidates match the wikilink |
| `cycle_detected` | warning | Circular reference chain detected |
| `invalid_frontmatter` | warning | Malformed YAML in frontmatter |
| `orphaned_asset` | warning | Asset not referenced by any note |
| `broken_entity` | error | Model document missing required metadata |
| `unsupported_file` | warning | File type not supported for indexing |

### Severity Levels

- **warning**: Issue detected but operation continues
- **error**: Serious issue that may affect results

### Strict Mode

Use `--strict` to fail commands when any diagnostic is emitted:

```bash
tembo --strict index ./vault
```

This is useful for CI/CD pipelines or pre-commit hooks.

## Integrity Checks

Some diagnostics are produced through SQL-backed integrity checks after table registration:

### Orphaned Assets

Assets (images, PDFs) that are not referenced by any note:

```sql
SELECT path FROM assets
WHERE path NOT IN (
  SELECT DISTINCT UNNEST(references) FROM nodes
)
```

### Broken Entities

`Model` type documents missing required `version` field in metadata:

```sql
SELECT path FROM nodes
WHERE entity_type = 'Model'
AND metadata NOT LIKE '%version%'
```

These checks live close to the query layer, making them easy to extend with new SQL rules.

## Using Diagnostics

### Viewing Diagnostics

Diagnostics stream to stderr. Redirect to a file:

```bash
tembo index ./vault 2> diagnostics.jsonl
```

Or watch them in real-time:

```bash
tembo index ./vault 2>&1 | jq
```

### Filtering Diagnostics

Use standard CLI tools to filter:

```bash
# Only broken links
tembo index ./vault 2>&1 | grep broken_link | jq

# Count by kind
tembo index ./vault 2>&1 | jq -r '.kind' | sort | uniq -c

# Errors only
tembo index ./vault 2>&1 | jq 'select(.severity == "error")'
```

### Integration with Editors

Many editors can parse stderr JSON output for inline display. Check your editor's documentation for JSON diagnostic support.

## Rendering and Diagnostics Integration

The render and serve commands also emit diagnostics:

- **Broken links**: Links in rendered HTML that couldn't resolve
- **Missing assets**: Referenced files that don't exist
- **Theme issues**: Missing required template files

This ensures the rendered site is consistent with the indexed vault state.
