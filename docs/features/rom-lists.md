# ROM Lists workflows

## Manage ROM lists

Use **New list** to choose available entries from the managed library. Choose a system in the sidebar to edit its entries. Drag the divider to resize the Systems panel; the width is remembered between launches. Long system names show an ellipsis when space is tight so their game counts remain visible; hover a shortened name to see it in full. Focus the divider and use the arrow keys to adjust it by 16 pixels, or **Home**/**End** to select its minimum/maximum width. **Select all** and **Deselect all** apply to the entire system, including entries hidden by search. **Save list** keeps you in the editor, and **Use in Compare** opens the saved list in Compare. Folder aliases such as `MD`, `Genesis`, and `megadrive` match the same system. The system logos are bundled for offline use.

Lists and archived lists live in the active library database. Membership uses stable managed entry IDs. **Delete list** archives the list and retains its ROM files.

The bundled folder catalogue is [`core/src/system-folders.json`](../../core/src/system-folders.json). Owner-defined aliases and non-ROM decisions are stored separately in `%APPDATA%\local.romcurator.desktop\folder-mappings.json`.

ROM Lists can show existing thumbnails from the managed artwork store. Compare shows the saved list’s selected artwork type from ROMnomicon’s local artwork store.
