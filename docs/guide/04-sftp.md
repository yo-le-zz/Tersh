# SFTP explorer

Open it with `o` on a connected server in Servers, or press F3.

## Keys

  Enter open folder · Backspace go up · r refresh
  d download (to the folder Tersh was started from) · u upload (type a path, or drop a file on the terminal window)
  e edit a remote file with your local editor ($VISUAL or $EDITOR); changes are uploaded when you quit the editor
  n new folder · m rename · c copy · M move · x delete (asks first) · p change permissions (octal, like 644)
  f find files by name · C compare the folder with a local folder
  a actions added by plugins (checksum, preview, size...)

## Good to know

Transfers run in the background and can overlap; their progress is shown at the bottom. Interrupted transfers resume where they stopped. Remote file names are never trusted as local paths.
