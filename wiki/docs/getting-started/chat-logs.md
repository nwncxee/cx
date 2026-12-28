# Chat Logs

CX saves your chat to dated text files while you play, and has a browser in the game to search them. Both work with the CX chat window and with the game's own.

The settings are under **`/settings` → Interface → Chat → Chat logging**. Turn off **Enable chat log rotator** (`chatlog.enabled`) to save nothing.

## The files

Every session is written twice, in two folders under `logs/chat` in your NWN user folder:

- `cx` holds the files the log browser reads, with area changes and speakers marked.
- `legacy` holds the same chat in the game's own log format, for tools that expect it.

## When a new file starts

**New file per** (`chatlog.split`) decides this:

| Choice | What you get |
| --- | --- |
| **Session** | A file for each login. |
| **Day** | A file for each character and day. Logging in again the same day adds to it. |
| **Day, all characters** | A file for each server and day, whatever your character is called. The file in `cx` notes the character's name at each login. |

A server can rename your character while you play, for example when you change a public description. The log carries on in the same file. The new name can still show up in the next login's file name; pick **Day, all characters** if your name changes a lot.

**Folder layout** (`chatlog.layout`) sorts the files by server, by server and character, or not at all.

## Saving logs somewhere else

Type the full path of a folder in **Save logs to folder** (`chatlog.dir`), for example `D:\NWN Logs`. CX makes the folder if it isn't there, saves new logs in it, and the log browser reads from it. You can change it while you play: the session goes on in the new folder.

Logs you already have stay in the game's folder. **Copy existing logs there** (`chatlog.copyold`) copies them to your folder so the browser lists them again. It leaves the originals alone, and pressing it again copies only what is new. Once you have checked the copies, you can delete the originals yourself to free the space.

The folder has to be on a drive of your computer. On Windows, CX refuses a network path such as `\\server\share`: opening one signs you in to that server, and your logs hold your private tells. To keep logs on your own network storage, map it to a drive letter in Windows first.

If your folder can't be written to, for example because the drive is unplugged, CX saves to the game's logs folder and tells you in chat when you log in. It tries your folder again at the next login.

To go back to the game's folder, press the reset dot next to the setting.

## Reading and searching

Type `/logs`, bind **Log Browser hotkey** (`chatlog.key`), or press **Open Log Browser** in the settings. The browser lists your sessions, searches one or all of them, filters by channel and speaker, and copies or exports what you select.

**Open Logs Folder** opens the folder in use in your file manager and copies its path to the clipboard.

## Keeping the size down

Under Advanced settings, **Auto-delete after** and **Total archive cap** remove the oldest logs from the folder in use. Both are off by default. **Max file size** starts a new part when a file grows past it.
