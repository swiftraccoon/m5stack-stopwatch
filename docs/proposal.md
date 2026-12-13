# Familiar product and engineering goals

Familiar is a pet you can check on in a few seconds. An awake pet notices
you pick up the watch. Stroke it and it leans in. A longer visit lets
you play together, earn a new look or bring a snack home.

## What runs on the watch

| Design goal | How the firmware serves it |
| --- | --- |
| Make a short visit count | Care changes your pet’s mood and bond. Wishes give an immediate goal. Games award progress on completion. |
| Give each pet a history | The seed determines its name, temperament and favorite snack. Medals, stars and care milestones unlock food, outfits and visitors. |
| Give it a voice | [Short replies](mind.md) draw on temperament and three recent memories. Pets can echo a clap pattern with a tune and a dance. |
| Make it safe to put down | Your pet can sleep. Growth pauses while powered off. The [flash journal](development.md#pet-saves) keeps a previous checkpoint during writes. |
| Keep motion responsive | Touch interrupts and sampled keys feed each update. Idle drawing slows to every second and then every fourth scan before the screen turns off. [Measure presentation](development.md#measure-animation) with transfer timestamps. |
| Reward quiet time | A five-minute screen rest grows a find. Steady battery play can attract a moon moth. Stars reward quiet time regardless of the power source. |
| Play with the watch | Walk together, rock the pet to sleep or tilt to balance a light. [Daily invitations](calendar.md) respond to local time. |
| Share a visit | Exchange gifts over [ESP-NOW or Bluetooth](social-protocol.md). A friend with a phone can [cheer via local Wi-Fi](phone.md). |
| Fit a round 466×466 display | Render at 233×233 in internal SRAM, double pixels into the transfer buffer and send changed windows. [Display readback](driver-notes.md#verify-the-controller) checks the green channel. |

[Watch controls](ux.md) describe player-visible behavior. The
[contributor guide](../CONTRIBUTING.md) maps those behaviors to Rust code.

## Open design questions

- Can the 450 mAh battery sustain twelve hours of mixed use? Measure
  [active and dimmed current](power.md) before setting a runtime claim.
- Are the optional spoken replies, chirps and pulses helpful in a quiet room? Check volume,
  motor strength and the microphone threshold on several watches.
- Can two watches [complete a playdate](social-protocol.md#verification)
  consistently under packet loss? Verify that repeated searches release
  the radio, and measure the idle cost of the scheduler.
- How much energy does timed light sleep save over interrupt waits? Check pickup, elapsed time and USB recovery across long battery sessions.

## Background

The [original research and launch proposal](research.md) preserves the
product rationale, initial engineering estimates and bibliography.
