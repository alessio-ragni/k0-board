# The CarPlay request to Apple

An app shows up in CarPlay, even in the simulator and on one's own car, only once Apple has added
the CarPlay entitlement to the developer account.

- **Where:** https://developer.apple.com/contact/carplay/, signed in with the paid developer
  account. For this type of app the form asks for nothing but the type and the agreement (seen on
  16 December 2026): the text below is for when Apple asks, and for App Review.
- **App type to choose:** voice-based conversational app
  (`com.apple.developer.carplay-voice-based-conversation`, iOS 26.4 or later).
- **When:** after the mockup is approved, so that what is described here is what gets built.
- The *CarPlay Entitlement Addendum* on that page is a legal agreement: the account holder accepts it.

## App name

k0

## What the app does

k0 lets a software developer talk with the coding assistant sessions running on their own computer.
The sessions work on their own for minutes at a time, then stop to ask a question, to have a plan
approved, or to be told to go on. With k0 on iPhone the developer sees which sessions are waiting
and answers them, by voice or by typing.

## How it works in CarPlay

The whole experience is a spoken conversation.

- The first screen has four large buttons: *New story*, *To approve*, *To answer* and *Finished*. *Talk*
  and *Continuous* are in the corners. Each one leads to the voice control screen.
- With *Continuous* on, the app speaks by itself for the whole drive. It says which session needs the
  developer and what it asks, listens to the answer, and goes on to the next. When nobody needs an
  answer it is silent, and other audio comes back. The driver can speak over it at any moment, and
  *Stop*, said or pressed, ends it.
- The app says in one or two sentences what a session needs, and the driver answers aloud: the number
  of a choice, "go", or a short instruction.
- The driver can also dictate a new task, which the app reads back before creating it.
- Approving a plan or allowing a command always needs a spoken or tapped "yes" to that question.
  An unclear phrase is never taken as a yes.

## Why it belongs in the voice-based conversational category

Voice is the way in and the way out. The app listens, answers aloud and carries out what it was
asked. It shows no text or images in reply to a request, has no reading or typing in the car, and
every flow can be completed without touching iPhone.

## Templates used

- **Voice control**, while the app is speaking or listening, with at most two action buttons
  (*Yes* and *No*, *Show choices* and *Later*, or *Stop*), and *Home* and *Continuous* in the bar.
- **Grid**, four buttons to begin from: a new task, what to approve, what to answer, who has finished.
- **List**, for the sessions of a group (a name, its state and how long it has waited) and for the
  short choices of a question. It works with 12 items or fewer.
- **Alert**, when the developer's computer cannot be reached.

The hierarchy is never deeper than three templates, the root included.

## Audio

The audio session is active only while the app is speaking or listening, and recording happens only
with the voice control template on screen. Other audio comes back as soon as the exchange is over.
The app speaks with the system's own voices. What the driver says is written down by a speech model on
the user's own computer, and single words such as "stop" by the system's on-device recognition.

## Privacy

The app connects only to the user's own computer, over their private network. The recording goes there
to be written down, and its text to the coding assistant the user already runs. The recordings are not kept.

## Availability

The app is in development. It will first be installed on the developer's own devices, and may be
offered on the App Store later.

## Where each rule is met

Checked against the CarPlay Developer Guide of 13 October 2026
(https://developer.apple.com/download/files/CarPlay-Developer-Guide.pdf). Not part of the request.

| What the guide asks | In the mockup |
|---|---|
| Voice is the primary way to use it from the moment it opens | *Talk* and *Continuous* are on the first screen, and every button leads to the voice screen. k0 is silent until one is pressed: decided for an app installed by hand, to be looked at again before the App Store |
| Hold the audio session only while voice is in use | *Stop*, the end of an exchange and the quiet of *Continuous* go back to the first screen, with no audio held |
| No text or images in reply to a request | What is said appears beside the car on the page, never on the car's screen. The choices of a question are short labels to press |
| Voice control screen shown while voice is active, two action buttons at most | The speaking, listening and *Yes* / *No* screens |
| A grid has eight buttons at most | Four |
| Three templates deep at most | Grid, list, voice |
| Some cars show 12 items at most | The list stops at 12 |
| Never ask to pick up iPhone | *Your Mac isn't answering* offers only *Try again* |
| Notifications are not offered to this category | There are none |
