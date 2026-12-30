# Privacy notice

Jarvis Dictate recognises your speech on your own computer. Your audio is never uploaded. The text you dictate is never uploaded either. The only words we ever receive are the ones you choose to send: a correction, when you press **Help improve Jarvis**, or a message you write to us.

## Voice settings on your computer

If you turn on “Hey Jarvis”, Jarvis listens for the phrase on your computer. Voice setup saves a local voiceprint for matching the wake phrase and filtering microphone audio. Each computer has its own profile. You can remove it in Settings → Voice. Jarvis does not upload your voiceprint.

For personal spellings, you can review the last 500 characters of your most recent dictation within five minutes, with the **Fix** button in the bar or in Settings → Spellings.

## When you correct a word

When Jarvis gets a word wrong, you can press **Fix** in the bar, pick the word and type the right one. Nothing is saved or sent until you press a button:

- **Save on this computer** keeps the pair of words, for example “razor pay” and “Razorpay”, on your computer only.
- **Help improve Jarvis** keeps it on your computer and also sends it to us. See the next section.

You can remove any saved pair with **Delete** in Settings → Spellings.

While you dictate, Jarvis notices that you pressed a key that changes text, such as Backspace, but not which letters you type, so that it doesn't type into the middle of your own edit. This happens on your computer.

Mac version 1.8.0 could also notice words you corrected by hand. For that it read the text box you had just dictated into for up to 45 seconds, only on your computer and never password boxes. Version 1.8.1 no longer does this.

Windows testers can choose to keep dictation recordings locally and export a test report. If you enable recordings, review the report before sharing it. Background wake listening and voice setup are excluded from these reports.

## What the app sends over the internet

- **A daily check of public settings** with the Jarvis licence server (licence.jarvisdictate.com): the end date of the launch offer, the free weekly word limit, the price text and the word fixes we have approved for everyone. This request carries no personal data beyond what any web request carries (your network address, which we do not store).
- **Signing in** sends your email address, a random ID for your computer, the kind of computer (for example "Mac") and a short name for it (for example the model name, never your own name). It is used to find your plan and to count how many computers use it (up to 3).
- **Help improve Jarvis**, only when you press it, sends the words Jarvis typed and the words you changed them to (up to four words each), the language, whether you use Mac or Windows, the app version and a random ID. The app makes this ID only for these corrections. It is not the ID used for signing in, and it doesn't tell us your name, email or account. Jarvis doesn't send your voice or the rest of your text. Please don't send words you want to keep private.
- **Messages you send us** in the app or on the website carry what you write, the kind of device, and your email address if you give it.
- **Updates and speech-model downloads** come from GitHub.
- Apple's speech model for your language is downloaded once by macOS.

## What the licence server keeps

Your email address, your plan and when it ends, the list of your computers (random ID, short name, kind, first and last seen), and a log of sign-ins and plan changes. Sign-in codes are stored only as a keyed hash and expire after 10 minutes. For sign-in, network addresses are stored only as a keyed hash, for rate limiting, and cleared on the next scheduled cleanup after one day.

For each correction sent with **Help improve Jarvis** we store the words Jarvis typed, the words you changed them to, the language, the date, Mac or Windows, the app version and the random ID described above. We also count how often each pair of words was sent and by how many different IDs. We can see which corrections came from the same computer, but not whose computer it is, so deleting your account doesn't delete them. The developer of Jarvis reads the corrections to find words the app gets wrong. If a correction is approved, every Jarvis app receives that pair of words and uses it, without anything about who sent it. Each one is deleted after a year, and the count for a pair a year after it was last sent. To stop floods we also keep a keyed hash of the network address and of the correction, cleared on the next scheduled cleanup after one day.

Messages you send us are kept with the email address you gave and a keyed hash of your network address, so that we can answer and act on them. Write to support to have a message deleted.

If you join the student programme, we store your email and the duration of the grant. Lite synchronises the weekly word count for each computer, including computers removed during the week. We use the counts to calculate the shared allowance. Counts older than five weeks are cleared during scheduled cleanup and usage processing. We never need your dictated text for this.

## Payments

Payments are taken by Razorpay. We never see your card or UPI details. Razorpay tells the licence server that a payment was made, with the email, the plan and the payment reference. We store the amount, date and subscription reference. For rate limiting, checkout attempts record the email, time and a keyed hash of the network address. Attempts older than one day are cleared during scheduled cleanup and checkout processing.

## Deleting your data

**On your computer.** Uninstalling Jarvis deletes everything it stored there: settings, spellings, voice, sign-in and the speech model. On the Mac, use **Uninstall Jarvis** in Settings → About. If you only drag the app to the Trash, macOS keeps those files; Jarvis then offers to delete them when you install it again. On Windows, uninstall it in Settings → Apps and leave the box ticked. This works from version 1.12.0.

**Your account.** In the app, open Settings, then Account, then delete your account. It asks for a code sent to your email, then removes your account, computers and plan record from the licence server. We also remove your weekly usage and grant records and request cancellation of recurring payments. Contact support if you do not receive confirmation. We keep stopped subscription references and billing event logs so that later payment messages cannot reactivate a deleted plan. If you cannot sign in, contact support to request deletion.

## Questions

Write to [support@jarvisdictate.com](mailto:support@jarvisdictate.com).
