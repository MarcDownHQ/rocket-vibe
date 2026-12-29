# DEC-20261225-1c723b The GPUI app is checked from outside, as a screen reader and a mouse

**Kind** Rule

**Status** active

**Who** The maintainer asked for a full port with GTK as the reference. The agent chose how the port is checked.

**When** 2026-12-25

**What** `apps/desktop/tests/ui` starts the app as it is shipped, on an X11 screen, a D-Bus session, a home and a keyring of its own. It reads the screen over AT-SPI and sends real clicks, wheel turns and keys. The Rocket.Chat email challenge and the WebKit sign-in frames use loopback fixtures. Each Vibez check invites its own people on a Vibez server and acts as the second one through the API. WhatsApp is checked against `fake-whatsapp-sidecar`, never a real account, and calls against `fake-voice-sidecar`, without a sound device. The server's mails go to a mailbox of the checks' own. `scripts/ui-checks.sh` starts a new server in Docker and runs them all. The app has no switch for them: a new check is a script, not an `RV_SMOKE_` variable. Those stay for what no server and no click can show, such as the gallery, the soak and the notification cards. What is on screen is drawn with `readable`, or with a `role` and an `aria_label`, or neither the checks nor a screen reader find it.

**Why** The GTK app carries some eighty `RV_SMOKE_` variables, each driving widgets from inside, which skip the clicks, the keys and the focus a person goes through. From outside, the same check runs on any build, would run on another toolkit, and fails when a screen reader is told nothing.

**Where** `apps/desktop/tests/ui/run.py`, `apps/desktop/tests/ui/app.py`, `apps/desktop/tests/ui/x11.py`, `apps/desktop/tests/ui/vibez.py`, `apps/desktop/tests/ui/relay.py`, `apps/desktop/tests/ui/chooser.py`, `apps/desktop/tests/ui/mail.py`, `apps/desktop/scripts/ui-checks.sh`, `apps/desktop/docker/Dockerfile.ui`, `docker/compose.ui-checks.yml`, `.github/workflows/desktop.yml`, `.github/workflows/desktop-gpui.yml`, `.github/workflows/native-server.yml`, `apps/desktop/crates/rv-gpui/src/style.rs#readable`.

**Tests** `apps/desktop/tests/ui/check_sign_in.py`, `apps/desktop/tests/ui/check_rocket_email.py`, `apps/desktop/tests/ui/check_sign_in_frames.py`, `apps/desktop/tests/ui/check_messages.py`, `apps/desktop/tests/ui/check_clipboard.py`, `apps/desktop/tests/ui/check_keyboard.py`, `apps/desktop/tests/ui/check_rooms.py`, `apps/desktop/tests/ui/check_security.py`, `apps/desktop/tests/ui/check_email.py`, `apps/desktop/tests/ui/check_sharing.py`, `apps/desktop/tests/ui/check_later.py`, `apps/desktop/tests/ui/check_encryption.py`, `apps/desktop/tests/ui/check_whatsapp.py`, `apps/desktop/tests/ui/check_calls.py`, `apps/desktop/tests/ui/check_rich.py`, `apps/desktop/tests/ui/check_files.py`, `apps/desktop/tests/ui/check_live.py`, `apps/desktop/tests/ui/check_dialogs.py`, `apps/desktop/tests/ui/check_settings.py`, `apps/desktop/tests/ui/check_admin.py`, `apps/desktop/tests/ui/check_cards.py`.

**Evidence** On their first runs the checks found four defects that a day of manual comparison had missed: a jump button with nothing to jump to, uploads that pushed the message box out of the window, `.png.png` file names and words a screen reader was never told.

**Revisit** For Windows and macOS, whose accessibility interfaces are others, or if AT-SPI goes away.

**Alternatives** GPUI Kit's `driver` feature sees only the elements registered for it and needs a build of its own. GTK's way, a variable per check, puts the test code in the app.
