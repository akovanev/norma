---
name: readme-screenshot
description: Make a new screenshot of the whole Norma window for the README and replace assets/screenshots/norma.png with it. Use when the user asks to update or redo the README picture, or types /readme-screenshot.
---

# Update the README's screenshot

The live window cannot be captured from a Claude session, so the picture is
drawn by the headless UI test: the scenario `readme: the picture at the top
of the README` (`tests/ui/readme.rs`) opens this repository, shows every part
of the window, a conversation with three agents at work, Agents under the
sessions and a source file beside them, and saves one PNG (3400 by 2000).
It writes nothing unless `NORMA_SCREENSHOTS` is set.

## Steps

1. Run the scenario into a new temporary folder:

   ```sh
   dir=$(mktemp -d)
   NORMA_SCREENSHOTS="$dir" NORMA_UI_ONLY=readme cargo test --test ui
   ls "$dir"        # readme-picture.png
   ```

   If it does not compile or pass, say why and stop; change nothing.

2. Look at `$dir/readme-picture.png` (Read the image) and tell the user
   what it shows. If something is wrong (cut text, an empty part), fix the
   scenario or say so; do not replace the README's picture with a bad one.

3. Copy it over the README's picture:

   ```sh
   cp "$dir/readme-picture.png" assets/screenshots/norma.png
   ```

4. Say that the old picture is in git (`git checkout assets/screenshots/norma.png`
   brings it back), that nothing is committed, and that the picture was drawn
   offscreen in the dark theme, with the files of the repository as they are
   now (the tree and the Git count show uncommitted work).

To change what the picture shows (the conversation, the file, the size),
edit `tests/ui/readme.rs`.
