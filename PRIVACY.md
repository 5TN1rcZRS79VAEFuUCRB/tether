# Privacy policy

This covers the Tether apps and the Tether server at t.3500000.xyz.
Last changed: December 31, 2026.

**In short:** your messages, files, pictures and calls are end-to-end
encrypted, so the server can't read, see or hear them. Tether has no ads,
no analytics and no tracking, and nothing about you is sold.

## What the server keeps

| What | How long |
|---|---|
| Your username, public keys and when you signed up | Until you delete your account |
| The username you had before, if you change it, so nobody else takes it | 30 days |
| Your devices: name, type, when each was last connected, and its push token | Until you delete your account |
| Which accounts are in a conversation together (not its name or messages) | Until you leave it or delete your account |
| Messages on their way, encrypted, with who sent them and when | Until each of your devices has fetched them |
| Files you send, and what your own emojis look like, encrypted | 30 days, for an emoji counted from the last time it was used |
| Your profile picture and groups' pictures, encrypted | Until they're replaced or removed, or the account that uploaded them is deleted |
| A backup of your conversation history and your own emojis, and a second one of what's new since, encrypted with a key only your devices and your recovery key can unlock | Until a newer one replaces it or you delete your account |
| Whom you've written to for the first time, so that one account can't reach any number of strangers in a day | 30 days |
| Whom you've blocked | Until you unblock them, or either account is deleted |
| Reports you send about someone: both usernames, your reason and any message you include, all readable by whoever runs the server | Until the report has been dealt with or you delete your account |

There's no phone number or email address to give, and Tether never looks at
your contacts.

**While you're using Tether:** your device tells the server so, and your other
devices stay quiet. That's kept in memory only, until you stop. The server
also remembers, in memory only and for at most three days, which of your
phones it woke to show a message from which conversation, so that reading
it on another device can clear that notification.

**Calls in groups:** everybody in the group can see who's in its call. The
server asks the call relay for that when somebody looks, and doesn't keep it.

**IP addresses:** the server counts sign-ups, device links and account
recoveries per IP address for up to a day, in memory only. The call relay's
logs include the IP addresses and account ids of people in calls, until newer
entries replace them. That can take a month or more.

**Backups:** the server's database is backed up every night, and each backup
is kept for about two weeks. Deleted data is gone from them after that.

## Who else is involved

- **Cloudflare** passes traffic between the apps and the server, so it sees
  your IP address. Messages, files and pictures are encrypted before they get
  there.
- **Apple and Google** deliver notifications. They see that your device got
  one and when, but not who it's from or what it says.
- **GitHub** hosts the downloads.

Data is shown to anyone else only if the law requires it. Message contents
can't be, because the server doesn't have the keys.

## Servers that others run

Tether can be used with a server that somebody else runs. This policy isn't
about those: what they keep is up to whoever runs them. Messages, files,
pictures and calls are end-to-end encrypted there too.

Such a server can't wake your phone when there's something new, so it has the
one at t.3500000.xyz do that. That one then learns which phone to wake (its
push token), when, whether it's for a call, and the other server's IP address.
It passes this on to Apple or Google, and keeps none of it.

## On your device

Messages are stored in an encrypted database. Tether uses the camera,
microphone, photos and notifications only for calls and for what you choose to
send. The place a photo or video was taken at, which phones and cameras note
in the file, is removed before it's sent.

## Deleting your account

In Tether, on any device: Settings > You > Delete Account. You type your
username to confirm it, and it's done at once.

If you can't use the app any more, write to the address below, from any email
account, and say what your username is. You'll be asked for something that
shows it's yours.

Either way, your account goes with everything that's kept for it: your
username, keys and devices, which conversations you're in, your pictures, your
backup and the files you've sent. After about two weeks it's gone from the
server's own backups too. People you've talked to keep the messages you
already sent them.

## Children

Tether isn't for children under 13.

## Contact

Questions, requests or problems with someone on Tether:
[tetrahydramine@proton.me](mailto:tetrahydramine@proton.me)
