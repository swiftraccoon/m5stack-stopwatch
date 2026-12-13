# Birthdays and daily invitations

Every 24 hours of saved pet age brings a cake. At the next awake visit,
tap **MAKE A WISH** to blow out the candle and shower your pet with
confetti. The day number counts completed days together. Powering off
pauses growth. Birthdays work even when the watch clock is unset.

## A day together

A valid local date and time add a short invitation on your first awake
visit in each window. Tap the colored message below your pet. Ignore it
for six seconds to return to your usual wish.

| Local time | Invitation |
| --- | --- |
| 07:00–10:59 | Say good morning and catch a wave under a smiling sun. |
| 11:00–17:59 | Toss petals in March–May, pop bubbles in June–August, toss leaves in September–November or make snow in December–February. |
| 18:00–20:59 | Light a flight of lanterns. |
| 21:00–23:59 | Choose **ROCK TO SLEEP** to start the rocking activity. Press either button to cancel. |
| Midnight–06:59 | Quiet hours. No scheduled invitation. |

The clock never puts your pet to bed. If you choose the bedtime invitation,
finish rocking to put the pet to sleep and earn the usual activity reward.
Power reserve skips that invitation. The other celebrations are just for
fun. They leave stars, care, bond and wish progress untouched.

Finds and rewards take precedence. An invitation waits while the pet
sleeps or a game or menu is open. A daily invitation expires when its
time window ends. Birthdays take priority over daily invitations.

## Clock and recovery

[Clock setup](development.md#recover-a-lost-clock) uses local wall time.
Missing dates and backward readings pause daily invitations until a valid
reading catches up. The watch remembers offers and pending celebrations
in RAM. A restart can repeat a daily invitation or clear an unclaimed
birthday. Loading an older pet does not replay past birthdays.

## Preview

Run the [calendar example](../crates/familiar-app/examples/calendar.rs)
from the workspace root. The first command writes stills under
`target/preview/`. The second writes `birthday.apng` at 30 fps.

```sh
cargo +1.96.0 run --locked -p familiar-app --example calendar
cargo +1.96.0 run --locked -p familiar-app --example calendar -- motion
```
