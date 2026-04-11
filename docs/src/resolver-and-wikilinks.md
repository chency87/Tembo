# Resolver and Wikilink System

Tembo's resolver is responsible for processing wikilink references found in Markdown files and converting them into resolved edges in the graph. The resolver implements a sophisticated lookup system that prioritizes exact path matches before falling back to title and alias resolution, while also detecting broken links, ambiguous links, and cyclic dependencies.

## Wikilink Resolution Process

When Tembo encounters a wikilink like `[[target]]` in a Markdown file, it follows this resolution process:

1. **Normalization**: The raw target string is normalized (trimmed, lowercased) for consistent comparison
2. **Exact Path Match**: First attempt to match against normalized file paths (including extensionless paths)
3. **Stem Lookup**: Fallback to matching against file stems (filename without extension)
4. **Title/Alias Match**: Final attempt to match against node titles and aliases
5. **Result Classification**: 
   - Zero matches → broken link diagnostic
   - One match → resolved edge
   - Multiple matches → ambiguous link diagnostic

## Resolution Priority Order

Tembo follows this specific priority when resolving wikilinks:

1. **Exact path match** (e.g., `[[folder/note]]` matches `folder/note.md`)
2. **Extensionless path match** (e.g., `[[folder/note]]` matches `folder/note` if it exists as a file)
3. **Stem match** (e.g., `[[note]]` matches `note.md` or `note` regardless of folder)
4. **Title match** (e.g., `[[Note Title]]` matches a file with title: "Note Title")
5. **Alias match** (e.g., `[[Alias]]` matches a file that lists "Alias" in its aliases field)

This priority ensures predictable behavior where explicit path references take precedence over implicit title/alias references.

## Edge Construction

For each wikilink reference, Tembo creates an `EdgeRow` containing:

- `source_path`: The path of the file containing the wikilink
- `target_path`: The resolved path of the target file (None for broken/ambiguous links)
- `raw_target`: The original wikilink text as it appeared in the source
- `link_type`: Always "wikilink" for standard Markdown wikilinks
- `is_broken`: Boolean indicating if the link could not be resolved
- `ambiguous`: Boolean indicating if the link resolved to multiple possible targets

## Diagnostic Generation

The resolver generates three types of diagnostics during wikilink processing:

### Broken Links
Generated when a wikilink cannot be resolved to any existing file:
- Includes source file path and raw target text
- Helps authors fix incorrect or missing links

### Ambiguous Links
Generated when a wikilink resolves to multiple possible files:
- Includes source file path, raw target text, and count of matches
- Helps authors disambiguate by using more specific references

### Cycle Detection
Generated when wikilinks form circular dependencies:
- Detects cycles in the directed graph of file references
- Reports all files involved in each cycle
- Prevents infinite loops in rendering and querying

## Special Resolution Features

### Extensionless Path Support
Tembo supports linking to files without specifying their extension:
- `[[my-note]]` will match `my-note.md` if it exists
- This works because the resolver checks both path and extensionless path mappings

### Path-First Lookup
Actual file system paths take precedence over metadata-based lookup:
- A file named `notes/meeting.md` will be preferred for `[[notes/meeting]]` 
- Even if another file has title "meeting" or lists "meeting" as an alias

### Title and Alias Fallback
When no direct path match exists, Tembo falls back to checking:
- The `title` field from frontmatter
- The `aliases` array from frontmatter

This allows for more human-readable links while maintaining path-based linking as the primary mechanism.

## Performance Considerations

The resolver is optimized for fast lookups through:

- **BTreeMap indices**: Path, stem, title, and alias lookups use ordered maps for O(log n) performance
- **Single-pass processing**: All nodes are processed once to build lookup indices
- **Efficient set operations**: Candidate resolution uses set intersections and unions
- **Early termination**: Resolution stops as soon as a unique match is found at each priority level

## Example Resolution Scenarios

Given these files in the vault:
- `notes/project-update.md` (title: "Project Update", aliases: ["proj", "update"])
- `docs/api-reference.md` (title: "API Reference")
- `README.md` (title: "Home")

### Exact Path Match
`[[notes/project-update]]` → resolves to `notes/project-update.md`

### Extensionless Path Match
`[[docs/api-reference]]` → resolves to `docs/api-reference.md`

### Stem Match
`[[api-reference]]` → resolves to `docs/api-reference.md`

### Title Match
`[[Project Update]]` → resolves to `notes/project-update.md`

### Alias Match
`[[proj]]` → resolves to `notes/project-update.md`

### Broken Link
`[[nonexistent-file]]` → generates broken link diagnostic

### Ambiguous Link
If both `notes/idea.md` and `docs/idea.md` exist:
`[[idea]]` → generates ambiguous link diagnostic with 2 matches

## Integration with Indexing

The resolver operates after the scanning phase:
1. Scanner produces parsed files with extracted references
2. Resolver takes the nodes array and builds lookup indices
3. Resolver processes each node's references to create edges
4. Resolver runs cycle detection on the resulting edge set
5. Resolver returns both edges and diagnostics for inclusion in the final index

This clean separation allows the scanner to focus on file processing while the resolver handles the complex graph logic of link resolution.