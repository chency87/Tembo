# Scanner and File Indexing

Tembo's scanner is responsible for walking the vault filesystem, classifying files, extracting metadata, and building the initial index of nodes, edges, and assets. The scanner works in conjunction with the build state system to provide incremental scanning capabilities that avoid reprocessing unchanged files.

## Scanning Process

The scanning process follows these steps:

1. **Filesystem Traversal**: Using `ignore::WalkBuilder`, Tembo walks the vault root while respecting `.gitignore` patterns and skipping hidden files by default.

2. **Infrastructure Path Filtering**: Paths under `.tembo/` (used for config, state, and generated output) are automatically skipped to prevent indexing Tembo's own management files.

3. **File Classification**: Each file is classified by MIME type to determine if it's a supported Markdown, image, or PDF file, or an unsupported type that should be skipped with a diagnostic.

4. **Incremental Processing Check**: For supported files, Tembo checks the build state to see if the file has changed since the last scan by comparing metadata (size, modification time).

5. **Parsing and Metadata Extraction**: Changed or new files are parsed to extract frontmatter, content, wikilink references, and asset information.

6. **State Update**: The build state is updated with new parsing results and saved to disk for future incremental scans.

7. **Index Construction**: From all parsed files, Tembo constructs the `nodes`, `edges`, and `assets` tables that form the basis for querying and rendering.

## Build State System

Tembo maintains incremental state in `.tembo/state/state.db` (a SQLite database) to enable efficient rescanning:

- **Source State Tracking**: For each file, Tembo stores metadata, parsed content, and diagnostics from the last successful scan.
- **Change Detection**: By comparing current file metadata with cached state, Tembo can quickly identify unchanged files that can be skipped.
- **Stats Collection**: The scanner tracks added, changed, unchanged, and deleted files between scans for reporting.
- **Persistence**: State is automatically loaded at scan start and saved at scan end.

When a file hasn't changed since the last scan:
- The scanner increments the `unchanged` and `reused` counters
- Cached diagnostics are reapplied
- Cached parsed content is reused
- No filesystem reading or parsing occurs

## File Classification

Tembo classifies files into these kinds:

### Supported File Types
- **Markdown** (`text/markdown`): Parsed for frontmatter, content, and wikilink extraction
- **Image** (`image/*`): Treated as binary assets with basic metadata extraction
- **PDF** (`application/pdf`): Treated as binary assets with basic metadata extraction

### Unsupported Files
Any file not matching the above types is marked as unsupported and generates a diagnostic, but is otherwise ignored in the indexing process.

## Parsing Details

### Markdown Files
Markdown files undergo frontmatter parsing followed by content processing:

1. **Frontmatter Extraction**: YAML frontmatter is parsed to extract:
   - Standard fields: `title`, `aliases`, `tags`, `date`
   - Knowledge fields: `doc_type`, `knowledge_type`, `entities`, `events`
   - Custom metadata: Stored as JSON in the `metadata` column

2. **Content Processing**: 
   - Raw Markdown content is stored in `content_raw` (for Markdown nodes)
   - Wikilink references (`[[link]]`) are extracted into the `references` list
   - Content hash is computed for change detection

### Image and PDF Files
Binary assets are processed to extract basic metadata:
- File size and MIME type are always recorded
- For images: dimensions may be extracted (currently null/not implemented)
- For PDFs: page count and title may be extracted (currently null/not implemented)

## Diagnostic Generation

During scanning, the following diagnostics may be generated:

- **Unsupported Files**: For files with unrecognized MIME types
- **Invalid Frontmatter**: For Markdown files with malformed YAML frontmatter
- These diagnostics are collected per-file and incorporated into the final index

## Incremental Scanning Benefits

The incremental scanning system provides significant performance improvements:

- **Fast Rescans**: Unchanged files are skipped entirely, reducing I/O and CPU usage
- **Consistent Diagnostics**: Cached diagnostics ensure the same issues are reported until files actually change
- **Efficient State Management**: Only changed files contribute to scan statistics
- **Reliable Change Detection**: File metadata comparison is more reliable than timestamp-only approaches

## Example Scan Output

After running `tembo index`, you'll see output similar to:

```
indexed nodes=42 edges=58 assets=7 added=2 changed=1 unchanged=35 deleted=0 reused=35
```

Where:
- `nodes`: Number of Markdown files indexed
- `edges`: Number of wikilinks extracted from nodes
- `assets`: Number of image/PDF files indexed
- `added`: New files since last scan
- `changed`: Modified files since last scan
- `unchanged`: Files identical to last scan
- `deleted`: Files removed since last scan
- `reused`: Unchanged files that had their parse results reused

This output gives immediate insight into what changed in your vault since the last indexing operation.