# How Tether works

- **Messages** are encrypted with [MLS](https://www.rfc-editor.org/rfc/rfc9420)
  (via [OpenMLS](https://github.com/openmls/openmls)). Every conversation,
  one-to-one or group, is an MLS group holding every device of every member.
  The server sees who talks to whom, but not what they say.
- **Accounts** have an identity key that signs a certificate for each device.
  A new device is linked by typing the 12-digit code it shows on one you
  already have. Half of the code never goes to the server: the two devices
  run a password check with it (SPAKE2), so the server can't step in
  between. The account page lists your devices and when each was last used. One
  you lost can be removed there: it's signed out at once, and everyone's
  conversations go on without it. You can sign out a device itself too, which
  erases what's on it. Compare safety
  numbers to be sure you're talking to the right person.
- **A new phone or computer** gets your messages by being linked, not by
  copying: what a device stores can only be opened with a key that never
  leaves it. So link the new one before you give the old one away. Android's
  own move to a new phone leaves Tether out, and where messages turn up
  without their key all the same, Tether says so and offers to start over.
- **A recovery key** brings your account and chats back when every device is
  gone. What opens the account is on the server, encrypted with that key, and
  so is a backup of your chats: all of them every few hours, and what's new
  since then whenever you've written something or leave Tether. What the others
  wrote while you had no device wasn't encrypted for the new one. So it asks for
  that in each chat, and their devices say again what their owner wrote,
  encrypted for the new device alone. They only do that for someone whose
  device is gone, and only from when it was in that chat. Nobody reads there
  that you left, since you didn't.
- **Group changes** are signed but not encrypted, so the server can check them
  and keep one order: the first change for each epoch wins, and the other
  device catches up and tries again. A device that missed a change can't read
  what comes after it. It finds that out by asking the server, and then asks
  the others, encrypted, to put it back in; what it had to say waits until
  then.
- **No connection?** Messages and files wait on the device and go by
  themselves, in order, once the server can be reached, for up to a day. A
  phone does that with the app closed, too (an iPhone when it sees fit).
  Any that still weren't sent say so, also in the chat list and with a
  notification, and one tap tries them again. Reactions, edits and deletions
  show at once and reach the others the same way, and a group you leave is
  left at once, on all your devices; the others hear of it when they can. When
  two of your devices edit a message or react to it at about the same time,
  the later one counts everywhere.
- **Files** are encrypted on the device before upload; the key travels inside
  the encrypted message. The app says how far a transfer is, and a download that
  broke off goes on from where it was. Photos and videos go without the place
  they were taken at, and otherwise as they are. A file can be 100 MB; phones
  make a longer video just small enough, in the ordinary colours if it was
  filmed in HDR. A text longer than 64 KB, such as a log, goes as a text file.
  What you picked stays with its chat until you send it.
- **Emojis** can be written by name: `:smi` offers those it could be the start
  of, and `:smile:` turns into the emoji. You can make your own out of a picture
  or a GIF and use them in any chat, and as reactions; they're on all your
  devices. What one looks like goes along with the message, encrypted like a
  file, so whoever gets it needs nothing to see it, and can keep it as one of
  theirs. An older version of Tether shows its name. A stranger's isn't fetched
  before you accept them. The server keeps those files for 30 days, so whoever
  uses one later puts it there again.
- **Calls** run through [LiveKit](https://livekit.io) with end-to-end
  encryption. The media key comes from the conversation's MLS state, and
  changes whenever members do. The server only hands call tokens to members,
  and tells only them who's in a call.
  Between two people it rings. In a group, a call waits for whoever wants to
  join: the others get a notification with a button for that, and there's
  nothing to turn down. For as long as it goes on, the list of chats says who's
  in it. Whoever you'd like to have there can be rung, one by one.
  Video goes out in two or three sizes at once, so everyone gets the one that
  suits their window and connection. When that gets slower, the picture makes
  way for the voices, and gets smaller instead of freezing; shared text stays
  sharp and moves less, a game the other way round. When a phone or a laptop
  gets into another network, the call goes on there within a second or two.
  When the connection is lost for longer, Tether joins the call again by itself,
  for up to a minute and a half. During a call, Tether goes before games on
  Windows.
  Everybody hangs on one line, which moves with the voice of whoever is
  talking. You can turn each of them up or down for yourself, and they stay
  like that in the next calls. A shared screen gets the room by itself, and on
  a computer, what you show sits in a corner you can drag it to. There, keys of
  your choice mute and deafen you while a game has the keyboard. On a phone,
  cameras fill the display, and the line runs between them. You're small in a
  corner, which you can choose, or among the others once there are four of you.
  A double tap makes one of them large, and everybody else stays there, small.
  Names and buttons go after a few seconds; a tap brings them back. A shared
  screen, or else the picture of whoever talked last, goes on in a small window
  when you go to another app. On Android it has buttons to mute yourself and to
  leave.
- **On the device**, everything is kept in a SQLCipher database whose key lives
  in the platform's key store.
- **Notifications** say what a message says, show its photo and who it's from,
  and can be answered or marked as read where they are. They change when the
  message is edited, and go when it's deleted or read on another device.
  Reactions to your messages, and mentions in groups you muted, count too;
  what they show is up to you, on each device: name and message, just the
  name, or neither. A missed call offers to call back, or to join it
  while a group is still in it. On the desktop, Do Not
  Disturb (in the main menu, and the tray's) keeps them and the ringing away
  for a while, and on Windows only what's meant for you makes a sound while a
  game or a film has the whole screen. Push notifications
  only wake the app and carry nothing but ids.
- **Servers** can be run by anyone ([how](server.md)), and don't know of each
  other. Apple and Google take pushes only from whoever made an app, so
  another server has Tether's wake the phones on it: a phone gets a ticket
  there, with its push token sealed in it, and gives it to its own server.
  That one can't open it, and it's another one on each server
  (`server/src/tickets.rs`).
- **Finding your way**: the box over the chats finds them by name or by who's
  in them, finds people from your groups (on the desktop), finds messages in
  all of them by their words, and starts a chat
  with a username you haven't talked to yet. Someone who isn't here can be
  sent an invitation from a new chat, or from the account page on the phones.
  What you were writing stays in its chat, also after the app was closed (in
  the same encrypted database), lines mark each day and what's new, a chat
  with a lot unread opens where you left off, and a chat's name at the top
  opens its details: who's in it, a search of just that chat, every photo,
  file and link in it, safety numbers, leaving and blocking.
  A message counts as read, and says so to whoever sent it, once its chat is
  in front of you: not while the app is in the background, a call covers the
  chat or nobody has touched the computer for two minutes.
  A chat can be muted for an hour, eight hours, a week, or until you turn it
  back on. Messages can be sent on to other chats, and photos and videos open
  out of the chat over the whole screen (on computers over the window, which a
  button gives the whole screen), to go through and save. Typing `@` in a group
  offers the people in it, and a message's menu (on the desktop, pointing at a
  reaction) says who reacted. People you blocked are listed in the settings, to
  let back in, and a group you're no longer in can be deleted from the list.
  On the phones, hold a chat to pin it, mute it or mark it
  as unread, or drag it to the side to mark it as read or to mute it. Drag a message
  sideways to answer it (to the right on Android, to the left on iPhones and
  iPads), hold one to react, and tap one for its time. An answer can be text,
  pictures, files or a voice message. On the phones, hold the microphone to
  record one and let go to send it: slide away to cancel, or up to let go without
  sending yet, as a tap does. On an iPhone, held to the ear, a voice message
  plays there. The line of a voice message swings as far as somebody talked loudly,
  while it's recorded and afterwards; how loud it is goes along with the message, and in
  one from an older version the line swings evenly. Voice messages in a row play one after
  the other, up to twice as fast. What you pin, mute or mark
  as unread is kept on that device alone. Other Android apps can share
  pictures, files and text into a chat; the first few are in the share sheet itself.
  On an iPhone, holding a chat shows its latest messages, too, and what someone
  shows in a call stays in a corner while you're in your chats. On the desktop,
  point at a message for its buttons, drop files on a chat to send them, and
  press Ctrl+? for the keyboard shortcuts.
  The list there says where someone mentioned you.
  Pinned chats go where you drag them.
  The chat that was open when you quit is open again the next time.
  Searching happens on the device, in its encrypted database: the server never
  hears what you look for.
- **Updates**: the apps ask their own Tether server about newer versions, not
  GitHub, every hour. On Windows and Linux a new one comes by itself and is
  put in place while the window is closed or nobody's at the computer, never
  in a call, or else when Tether starts the next time; a banner by the chats
  does it right away, or once the call is over. If it can't be installed, the
  banner says why, and leads to the release's page when trying again doesn't
  help (`desktop/src/update.rs`). On Android the banner has you allow Tether
  to install apps the first time. After that, new ones come by themselves
  there too (Android 12 or newer): over Wi-Fi, while nobody's using the phone.
  That takes Tether's notifications away, so it waits up to three days for
  you to see them (`Updates.kt`). Android shows nothing while it checks and
  installs one, for up to half a minute, so the banner says it. It compiles the
  new version on the way, so that's as fast from the start as it will be. Apple
  updates iPhones. An app only takes a version signed with the project's key,
  which neither the server nor GitHub has (`core/src/update.rs`).
- **Formatting**: messages are sent as typed, and shown with the part of
  Markdown that suits chat (`**bold**`, `*italic*`, `~~struck~~`, `` `code` ``,
  code blocks, `> ` quotes and lists). The core works it out
  (`core/src/markup.rs`), so every app shows it alike; previews and
  notifications leave the markers out.
