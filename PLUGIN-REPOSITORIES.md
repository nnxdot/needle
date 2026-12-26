# Needle plugin repositories

Open **Settings → Sources and plugins** (or **Plugins**) and choose **Plugins and repositories**. Paste a plugin or repository URL. Needle saves repositories on this device. Choose **Review** to fetch one plugin and read its origin and permissions. **Add** installs it turned off. Use the main plugins list to turn it on or off.

**Refresh** replaces a saved index after a successful download and validation. **Remove repository** forgets the index and leaves installed plugins alone. **Installed from links** includes both direct and repository installs. Check an individual version there or use **Update now** to check all installed links. Confirm **Uninstall** to remove the selected plugin and its local files.

## Publishing an index

Host a UTF-8 JSON document at a stable HTTPS address. This example uses illustrative URLs.

```json
{
  "needle_repository": 1,
  "name": "Example Music",
  "plugins": [
    {
      "id": "example-catalogue",
      "name": "Example catalogue",
      "version": "1.2.0",
      "author": "Example Music",
      "description": "Search the catalog and play albums.",
      "mark": "M3 2L14 8L3 14Z",
      "url": "catalogue/plugin.json"
    },
    {
      "id": "example-lyrics",
      "name": "Lyrics",
      "version": "2.0.0",
      "url": "https://plugins.example.org/lyrics/plugin.json"
    }
  ]
}
```

Each entry needs a unique plugin ID, name, version and URL. Author, description and mark are optional. The mark uses the same monochrome SVG path format as a plugin. Include at most 512 entries and keep the index within 1 MiB. A relative URL resolves against the index URL. An HTTPS index must use HTTPS plugin links.

Each child URL serves an existing [Needle plugin list](crates/needle-core/src/plugin_link.rs) with the same ID. Use the exact stable direct URL already distributed to users. Existing installations keep checking that URL for updates, including after a repository is removed.

The index supplies display metadata only. Needle checks the plugin files against the list hashes and confirms the manifest and permissions independently. An index cannot confer verified status or redirect an installed plugin to a different update source. Updates requesting additional permissions still require approval.

## Version history

The individual plugin list can include an optional plain-text `release_notes` string. Use a brief summary of the changes in that version. Needle stores the most recent 12 successful version changes locally for each linked plugin. Each entry includes the previous and new versions, the installation time and up to 512 characters of notes. A first installation, an unchanged reinstall or an update awaiting permission adds no entry. Older lists continue to work without notes.

The core and mobile bridge can read this history. It has no dedicated screen in this patch.
