# Privacy notice

Jarvis Dictate recognises your speech on your own computer. Your audio and the text you dictate are never uploaded, stored by us or shared.

## Voice settings on your computer

If you turn on “Hey Jarvis”, Jarvis listens for the phrase on your computer. Voice setup saves a local voiceprint for matching the wake phrase and filtering microphone audio. Each computer has its own profile. You can remove it in Settings → Voice. Jarvis does not upload your voiceprint.

For personal spellings, you can review the last 500 characters of your most recent dictation within five minutes, or leave **Learn repeated edits automatically** on (Mac only) so Jarvis checks only the active non-password text box you just dictated into for 15 seconds after dictation stops and saves a spelling locally once you fix the same word twice. Everything stays on your device. Select **Forget** to remove any pair or turn the switch off in Settings → Corrections.

Windows testers can choose to keep dictation recordings locally and export a test report. If you enable recordings, review the report before sharing it. Background wake listening and voice setup are excluded from these reports.

## What the app sends over the internet

- **A daily check of public settings** with the Jarvis licence server (licence.jarvisdictate.com): the end date of the launch offer, the free weekly word limit and the price text. This request carries no personal data beyond what any web request carries (your network address, which we do not store).
- **Signing in** sends your email address, a random ID for your computer, the kind of computer (for example "Mac") and a short name for it (for example the model name, never your own name). It is used to find your plan and to count how many computers use it (up to 3).
- **Updates and speech-model downloads** come from GitHub.
- Apple's speech model for your language is downloaded once by macOS.

## What the licence server keeps

Your email address, your plan and when it ends, the list of your computers (random ID, short name, kind, first and last seen), and a log of sign-ins and plan changes. Sign-in codes are stored only as a keyed hash and expire after 10 minutes. Network addresses are stored only as a keyed hash, for rate limiting, and cleared on the next scheduled cleanup after one day.

If you join the student programme, we store your email and the duration of the grant. Lite synchronises the weekly word count for each computer, including computers removed during the week. We use the counts to calculate the shared allowance. Counts older than five weeks are cleared during scheduled cleanup and usage processing. We never need your dictated text for this.

## Payments

Payments are taken by Razorpay. We never see your card or UPI details. Razorpay tells the licence server that a payment was made, with the email, the plan and the payment reference. We store the amount, date and subscription reference. For rate limiting, checkout attempts record the email, time and a keyed hash of the network address. Attempts older than one day are cleared during scheduled cleanup and checkout processing.

## Deleting your data

In the app, open Settings, then Account, then delete your account. It asks for a code sent to your email, then removes your account, computers and plan record from the licence server. We also remove your weekly usage and grant records and request cancellation of recurring payments. Contact support if you do not receive confirmation. We keep stopped subscription references and billing event logs so that later payment messages cannot reactivate a deleted plan. If you cannot sign in, contact support to request deletion.

## Questions

Write to [support@jarvisdictate.com](mailto:support@jarvisdictate.com).
