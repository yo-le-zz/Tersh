# SFTP explorer

Open it with `o` on a connected server in Servers, or press F3.

## Keys

  Enter open folder · Backspace go up · r refresh
  d download a file or folder (to the folder Tersh was started from) · u upload a file or folder (type a path, or drop it on the terminal window)
  X cancel all running transfers · E show the errors of the last folder transfer
  e edit a remote file with your local editor ($VISUAL or $EDITOR); changes are uploaded when you quit the editor
  n new folder · m rename · c copy · M move · x delete (asks first) · p change permissions (octal, like 644)
  f find files by name · C compare the folder with a local folder
  a actions added by plugins (checksum, preview, size...)

## Good to know

Transfers run in the background and can overlap; their progress is shown at the bottom. Two transfers cannot write to the same place at once. Interrupted or cancelled transfers leave `.tersh-part` files and resume where they stopped, as long as the source did not change. Remote file names are never trusted as local paths.

## Folders

A folder transfer copies everything inside it, four files at a time, and shows `files done/total · current file`. A file that already exists with the same size is skipped, even if its content differs: delete it first to force a new copy. Symbolic links and special files are ignored. A file that fails does not stop the others; the errors are listed when the transfer ends.
